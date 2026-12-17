//! Lector mínimo de ficheros .xlsx.
//!
//! Las librerías habituales de Rust leen los valores pero no el color de fondo
//! de las celdas, y en la hoja de Mario el color indica el estado del juego.
//! Este lector saca ambas cosas: valores (texto, número, fecha) y color de relleno.

use std::collections::HashMap;
use std::io::{Read, Seek};

use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Empty,
    Text(String),
    Number(f64),
    /// Celda numérica con formato de fecha.
    Date {
        year: i32,
        month: u32,
        day: u32,
    },
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// Columna empezando en 0 (A = 0).
    pub col: u32,
    pub value: Value,
    /// Color de relleno sólido en RGB, si lo hay.
    pub fill: Option<[u8; 3]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Fila empezando en 1, como en Excel.
    pub index: u32,
    pub cells: Vec<Cell>,
}

impl Row {
    pub fn cell(&self, col: u32) -> Option<&Cell> {
        self.cells.iter().find(|c| c.col == col)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Row>,
}

#[derive(Default)]
struct Styles {
    /// Por cada índice de estilo (`s` de la celda): (es fecha, relleno).
    xfs: Vec<(bool, Option<[u8; 3]>)>,
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::Invalid(format!("El Excel no se puede leer: {}", msg.into()))
}

fn attr(e: &BytesStart, name: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == name)
        .and_then(|a| a.unescape_value().ok().map(|v| v.into_owned()))
}

fn read_entry<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
) -> AppResult<Option<String>> {
    let mut file = match zip.by_name(name) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(bad(e.to_string())),
    };
    let mut s = String::new();
    file.read_to_string(&mut s)
        .map_err(|e| bad(e.to_string()))?;
    Ok(Some(s))
}

fn parse_rgb(argb: &str) -> Option<[u8; 3]> {
    let hex = match argb.len() {
        8 => &argb[2..],
        6 => argb,
        _ => return None,
    };
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn is_date_format(id: u32, custom: &HashMap<u32, String>) -> bool {
    if (14..=22).contains(&id) || (45..=47).contains(&id) {
        return true;
    }
    let Some(code) = custom.get(&id) else {
        return false;
    };
    // Quita textos entre comillas y bloques [..] antes de buscar d, m o y.
    let mut clean = String::new();
    let (mut in_quote, mut in_bracket) = (false, false);
    for ch in code.chars() {
        match ch {
            '"' => in_quote = !in_quote,
            '[' if !in_quote => in_bracket = true,
            ']' if !in_quote => in_bracket = false,
            _ if !in_quote && !in_bracket => clean.push(ch.to_ascii_lowercase()),
            _ => {}
        }
    }
    clean.contains('d')
        || clean.contains('y')
        || (clean.contains('m') && !clean.contains('h') && !clean.contains('s'))
}

fn parse_styles(xml: &str) -> AppResult<Styles> {
    let mut reader = Reader::from_str(xml);
    let mut custom_fmts: HashMap<u32, String> = HashMap::new();
    let mut fills: Vec<Option<[u8; 3]>> = Vec::new();
    let mut xfs = Vec::new();
    let (mut in_fills, mut in_cell_xfs) = (false, false);
    let mut current_fill: Option<Option<[u8; 3]>> = None;
    let mut solid = false;
    loop {
        let ev = reader.read_event().map_err(|e| bad(e.to_string()))?;
        match &ev {
            Event::Start(e) | Event::Empty(e) => {
                let empty = matches!(ev, Event::Empty(_));
                match e.local_name().as_ref() {
                    b"numFmt" => {
                        if let (Some(id), Some(code)) =
                            (attr(e, b"numFmtId"), attr(e, b"formatCode"))
                            && let Ok(id) = id.parse()
                        {
                            custom_fmts.insert(id, code);
                        }
                    }
                    b"fills" if !empty => in_fills = true,
                    b"fill" if in_fills => {
                        current_fill = Some(None);
                        solid = false;
                        if empty {
                            fills.push(None);
                            current_fill = None;
                        }
                    }
                    b"patternFill" if in_fills => {
                        solid = attr(e, b"patternType").as_deref() == Some("solid");
                    }
                    b"fgColor" if in_fills && solid => {
                        if let Some(rgb) = attr(e, b"rgb").and_then(|v| parse_rgb(&v)) {
                            current_fill = Some(Some(rgb));
                        }
                    }
                    b"cellXfs" if !empty => in_cell_xfs = true,
                    b"xf" if in_cell_xfs => {
                        let fmt: u32 = attr(e, b"numFmtId")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(0);
                        let fill: usize =
                            attr(e, b"fillId").and_then(|v| v.parse().ok()).unwrap_or(0);
                        xfs.push((fmt, fill));
                    }
                    _ => {}
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                b"fills" => in_fills = false,
                b"fill" if in_fills => {
                    if let Some(f) = current_fill.take() {
                        fills.push(f);
                    }
                }
                b"cellXfs" => in_cell_xfs = false,
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(Styles {
        xfs: xfs
            .into_iter()
            .map(|(fmt, fill)| {
                (
                    is_date_format(fmt, &custom_fmts),
                    fills.get(fill).copied().flatten(),
                )
            })
            .collect(),
    })
}

fn parse_shared_strings(xml: &str) -> AppResult<Vec<String>> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    let mut current = String::new();
    let (mut in_si, mut in_t, mut in_rph) = (false, false, false);
    loop {
        match reader.read_event().map_err(|e| bad(e.to_string()))? {
            Event::Start(e) => match e.local_name().as_ref() {
                b"si" => {
                    in_si = true;
                    current.clear();
                }
                b"t" if in_si => in_t = true,
                // Texto fonético (furigana): no forma parte del valor.
                b"rPh" => in_rph = true,
                _ => {}
            },
            Event::Empty(e) if e.local_name().as_ref() == b"si" => out.push(String::new()),
            Event::Text(t) if in_t && !in_rph => {
                current.push_str(&t.decode().map_err(|e| bad(e.to_string()))?);
            }
            Event::GeneralRef(r) if in_t && !in_rph => push_entity(&mut current, &r),
            Event::End(e) => match e.local_name().as_ref() {
                b"si" => {
                    in_si = false;
                    out.push(std::mem::take(&mut current));
                }
                b"t" => in_t = false,
                b"rPh" => in_rph = false,
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

/// Algunas versiones de quick-xml entregan las entidades (&amp; etc.) aparte.
fn push_entity(out: &mut String, r: &quick_xml::events::BytesRef) {
    let name = String::from_utf8_lossy(r.as_ref()).into_owned();
    let ch = match name.as_str() {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        n if n.starts_with("#x") => u32::from_str_radix(&n[2..], 16)
            .ok()
            .and_then(char::from_u32),
        n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
        _ => None,
    };
    if let Some(c) = ch {
        out.push(c);
    }
}

fn col_index(cell_ref: &str) -> Option<u32> {
    let mut col = 0u32;
    let mut any = false;
    for ch in cell_ref.chars() {
        if ch.is_ascii_alphabetic() {
            col = col * 26 + (ch.to_ascii_uppercase() as u32 - 'A' as u32 + 1);
            any = true;
        } else {
            break;
        }
    }
    any.then(|| col - 1)
}

/// Convierte un número de serie de Excel (sistema 1900) en fecha.
pub fn serial_to_date(serial: f64) -> Option<(i32, u32, u32)> {
    if !(1.0..2_958_466.0).contains(&serial) {
        return None;
    }
    // Días desde 1899-12-30 (esto absorbe el falso 29/02/1900 de Excel para fechas posteriores a marzo de 1900).
    let days = serial.floor() as i64;
    // Algoritmo de días civiles de Howard Hinnant, con época 1970-01-01.
    let z = days - 25569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    Some((y as i32, m, d))
}

fn parse_sheet(xml: &str, name: &str, shared: &[String], styles: &Styles) -> AppResult<Sheet> {
    let mut reader = Reader::from_str(xml);
    let mut rows: Vec<Row> = Vec::new();
    let mut row: Option<Row> = None;
    // Celda en curso: (columna, tipo, estilo).
    let mut cell: Option<(u32, Option<String>, usize)> = None;
    let mut text = String::new();
    let (mut in_v, mut in_is_t) = (false, false);

    let finish_cell = |row: &mut Option<Row>, col: u32, t: Option<&str>, s: usize, raw: &str| {
        let (is_date, fill) = styles.xfs.get(s).copied().unwrap_or((false, None));
        let value = match t {
            Some("s") => raw
                .trim()
                .parse::<usize>()
                .ok()
                .and_then(|i| shared.get(i))
                .map(|s| Value::Text(s.clone()))
                .unwrap_or(Value::Empty),
            Some("str") | Some("inlineStr") => Value::Text(raw.to_owned()),
            Some("b") => Value::Bool(raw.trim() == "1"),
            Some("e") => Value::Empty,
            _ if raw.trim().is_empty() => Value::Empty,
            _ => match raw.trim().parse::<f64>() {
                Ok(n) if is_date => serial_to_date(n)
                    .map(|(year, month, day)| Value::Date { year, month, day })
                    .unwrap_or(Value::Number(n)),
                Ok(n) => Value::Number(n),
                Err(_) => Value::Text(raw.to_owned()),
            },
        };
        if (value != Value::Empty || fill.is_some())
            && let Some(r) = row.as_mut()
        {
            r.cells.push(Cell { col, value, fill });
        }
    };

    loop {
        let ev = reader.read_event().map_err(|e| bad(e.to_string()))?;
        match &ev {
            Event::Start(e) | Event::Empty(e) => {
                let empty = matches!(ev, Event::Empty(_));
                match e.local_name().as_ref() {
                    b"row" => {
                        let index = attr(e, b"r")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(rows.len() as u32 + 1);
                        row = Some(Row {
                            index,
                            cells: Vec::new(),
                        });
                        if empty {
                            rows.push(row.take().unwrap());
                        }
                    }
                    b"c" => {
                        let col = attr(e, b"r")
                            .and_then(|r| col_index(&r))
                            .unwrap_or_else(|| {
                                row.as_ref()
                                    .map(|r| r.cells.last().map(|c| c.col + 1).unwrap_or(0))
                                    .unwrap_or(0)
                            });
                        let t = attr(e, b"t");
                        let s = attr(e, b"s").and_then(|v| v.parse().ok()).unwrap_or(0);
                        text.clear();
                        if empty {
                            finish_cell(&mut row, col, t.as_deref(), s, "");
                        } else {
                            cell = Some((col, t, s));
                        }
                    }
                    b"v" if cell.is_some() => in_v = true,
                    b"t" if cell.is_some() => in_is_t = true,
                    _ => {}
                }
            }
            Event::Text(t) if in_v || in_is_t => {
                text.push_str(&t.decode().map_err(|e| bad(e.to_string()))?);
            }
            Event::GeneralRef(r) if in_v || in_is_t => push_entity(&mut text, r),
            Event::End(e) => match e.local_name().as_ref() {
                b"v" => in_v = false,
                b"t" => in_is_t = false,
                b"c" => {
                    if let Some((col, t, s)) = cell.take() {
                        finish_cell(&mut row, col, t.as_deref(), s, &text);
                    }
                }
                b"row" => {
                    if let Some(r) = row.take() {
                        rows.push(r);
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(Sheet {
        name: name.to_owned(),
        rows,
    })
}

/// Lee las hojas cuyo nombre acepta `want`.
pub fn read_workbook<R: Read + Seek>(
    reader: R,
    want: impl Fn(&str) -> bool,
) -> AppResult<Vec<Sheet>> {
    let mut zip = zip::ZipArchive::new(reader).map_err(|_| bad("no es un fichero .xlsx válido"))?;
    let workbook =
        read_entry(&mut zip, "xl/workbook.xml")?.ok_or_else(|| bad("falta xl/workbook.xml"))?;
    let rels = read_entry(&mut zip, "xl/_rels/workbook.xml.rels")?.unwrap_or_default();
    let styles = match read_entry(&mut zip, "xl/styles.xml")? {
        Some(x) => parse_styles(&x)?,
        None => Styles::default(),
    };
    let shared = match read_entry(&mut zip, "xl/sharedStrings.xml")? {
        Some(x) => parse_shared_strings(&x)?,
        None => Vec::new(),
    };

    let mut targets: HashMap<String, String> = HashMap::new();
    let mut reader = Reader::from_str(&rels);
    loop {
        match reader.read_event().map_err(|e| bad(e.to_string()))? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"Relationship" => {
                if let (Some(id), Some(target)) = (attr(&e, b"Id"), attr(&e, b"Target")) {
                    let path = match target.strip_prefix('/') {
                        Some(abs) => abs.to_owned(),
                        None => format!("xl/{target}"),
                    };
                    targets.insert(id, path);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }

    let mut sheets_meta = Vec::new();
    let mut reader = Reader::from_str(&workbook);
    loop {
        match reader.read_event().map_err(|e| bad(e.to_string()))? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"sheet" => {
                if let (Some(name), Some(id)) = (attr(&e, b"name"), attr(&e, b"id")) {
                    sheets_meta.push((name, id));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }

    let mut out = Vec::new();
    for (name, rid) in sheets_meta {
        if !want(&name) {
            continue;
        }
        let path = targets
            .get(&rid)
            .ok_or_else(|| bad(format!("no encuentro la hoja {name}")))?;
        let xml = read_entry(&mut zip, path)?
            .ok_or_else(|| bad(format!("no encuentro la hoja {name}")))?;
        out.push(parse_sheet(&xml, &name, &shared, &styles)?);
    }
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    /// Crea un .xlsx pequeño en memoria para las pruebas.
    pub fn build_xlsx(sheets: &[(&str, &str)], shared: &[&str], styles: &str) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            let mut wb = String::from(
                r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>"#,
            );
            let mut rels = String::from(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
            );
            for (i, (name, xml)) in sheets.iter().enumerate() {
                wb.push_str(&format!(
                    r#"<sheet name="{name}" sheetId="{}" r:id="rId{}"/>"#,
                    i + 1,
                    i + 1
                ));
                rels.push_str(&format!(
                    r#"<Relationship Id="rId{}" Target="worksheets/sheet{}.xml"/>"#,
                    i + 1,
                    i + 1
                ));
                z.start_file(format!("xl/worksheets/sheet{}.xml", i + 1), opts)
                    .unwrap();
                z.write_all(
                    format!(r#"<worksheet><sheetData>{xml}</sheetData></worksheet>"#).as_bytes(),
                )
                .unwrap();
            }
            wb.push_str("</sheets></workbook>");
            rels.push_str("</Relationships>");
            z.start_file("xl/workbook.xml", opts).unwrap();
            z.write_all(wb.as_bytes()).unwrap();
            z.start_file("xl/_rels/workbook.xml.rels", opts).unwrap();
            z.write_all(rels.as_bytes()).unwrap();
            z.start_file("xl/styles.xml", opts).unwrap();
            z.write_all(styles.as_bytes()).unwrap();
            let sst: String = shared
                .iter()
                .map(|s| format!("<si><t>{s}</t></si>"))
                .collect();
            z.start_file("xl/sharedStrings.xml", opts).unwrap();
            z.write_all(format!("<sst>{sst}</sst>").as_bytes()).unwrap();
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    pub const STYLES: &str = r#"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="d/m"/></numFmts>
      <fills><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill>
      <fill><patternFill patternType="solid"><fgColor rgb="FFB6D7A8"/></patternFill></fill>
      <fill><patternFill patternType="solid"><fgColor rgb="FFFFE599"/></patternFill></fill></fills>
      <cellXfs><xf numFmtId="0" fillId="0"/><xf numFmtId="0" fillId="2"/><xf numFmtId="164" fillId="3"/><xf numFmtId="0" fillId="3"/></cellXfs></styleSheet>"#;

    #[test]
    fn reads_values_fills_and_dates() {
        let data = build_xlsx(
            &[
                (
                    "2024",
                    r#"<row r="1"><c r="A1" t="s"><v>0</v></c></row>
                           <row r="3"><c r="A3" s="1" t="s"><v>1</v></c><c r="B3" s="1"><v>12.5</v></c><c r="C3" t="str"><v>A &amp; B</v></c></row>
                           <row r="4"><c r="A4" s="3" t="inlineStr"><is><t>Inline</t></is></c><c r="B4" s="2"><v>45935</v></c></row>"#,
                ),
                ("Otra", r#"<row r="1"><c r="A1"><v>1</v></c></row>"#),
            ],
            &["JUEGOS", "Portal &amp; 2"],
            STYLES,
        );
        let sheets = read_workbook(Cursor::new(data), |n| n == "2024").unwrap();
        assert_eq!(sheets.len(), 1);
        let s = &sheets[0];
        assert_eq!(s.rows.len(), 3);
        let r3 = &s.rows[1];
        assert_eq!(r3.index, 3);
        assert_eq!(r3.cell(0).unwrap().value, Value::Text("Portal & 2".into()));
        assert_eq!(r3.cell(0).unwrap().fill, Some([0xB6, 0xD7, 0xA8]));
        assert_eq!(r3.cell(1).unwrap().value, Value::Number(12.5));
        assert_eq!(r3.cell(2).unwrap().value, Value::Text("A & B".into()));
        let r4 = &s.rows[2];
        assert_eq!(r4.cell(0).unwrap().value, Value::Text("Inline".into()));
        assert_eq!(r4.cell(0).unwrap().fill, Some([0xFF, 0xE5, 0x99]));
        assert_eq!(
            r4.cell(1).unwrap().value,
            Value::Date {
                year: 2025,
                month: 10,
                day: 5
            }
        );
    }

    #[test]
    fn serial_dates() {
        assert_eq!(serial_to_date(1.0), Some((1899, 12, 31)));
        assert_eq!(serial_to_date(61.0), Some((1900, 3, 1)));
        assert_eq!(serial_to_date(43892.0), Some((2020, 3, 2)));
        assert_eq!(serial_to_date(45935.0), Some((2025, 10, 5)));
    }

    #[test]
    fn column_letters() {
        assert_eq!(col_index("A1"), Some(0));
        assert_eq!(col_index("C12"), Some(2));
        assert_eq!(col_index("AA3"), Some(26));
        assert_eq!(col_index("12"), None);
    }

    #[test]
    fn rejects_non_xlsx() {
        assert!(read_workbook(Cursor::new(b"hola".to_vec()), |_| true).is_err());
    }
}

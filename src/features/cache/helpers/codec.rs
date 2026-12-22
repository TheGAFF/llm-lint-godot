use super::policy::intern_node_kind;
use crate::shared::models::{Function, Token};

const CODEC_VERSION: u8 = 1;

pub(crate) fn encode_functions(functions: &[Function]) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.byte(CODEC_VERSION);
    writer.usize(functions.len());
    for function in functions {
        writer.str(&function.fingerprint);
        writer.strings(&function.semantic);
        writer.strings(&function.operators);
        writer.bool(function.data_only);
        writer.str(&function.name);
        writer.bool(function.static_method);
        writer.usize(function.line);
        writer.usize(function.end_line);
        writer.usize(function.column);
        writer.usize(function.tokens.len());
        for token in &function.tokens {
            match token.binding {
                Some(binding) => {
                    writer.bool(true);
                    writer.usize(binding);
                }
                None => writer.bool(false),
            }
            writer.str(&token.text);
            writer.str(token.kind);
            writer.usize(token.start);
            writer.usize(token.end);
            writer.usize(token.line);
            writer.usize(token.end_line);
            writer.usize(token.column);
        }
        writer.usize(function.shape.len());
        for &kind in &function.shape {
            writer.str(kind);
        }
        writer.strings(&function.blockers);
    }
    writer.bytes
}

pub(crate) fn decode_functions(bytes: &[u8]) -> Option<Vec<Function>> {
    let mut reader = Reader { bytes, cursor: 0 };
    if reader.byte()? != CODEC_VERSION {
        return None;
    }
    let count = reader.usize()?;
    let mut functions = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        functions.push(decode_one(&mut reader)?);
    }
    Some(functions)
}

fn decode_one(reader: &mut Reader<'_>) -> Option<Function> {
    let fingerprint = reader.string()?;
    let semantic = reader.strings()?;
    let operators = reader.strings()?;
    let data_only = reader.bool()?;
    let name = reader.string()?;
    let static_method = reader.bool()?;
    let line = reader.usize()?;
    let end_line = reader.usize()?;
    let column = reader.usize()?;
    let token_count = reader.usize()?;
    let mut tokens = Vec::with_capacity(token_count.min(16384));
    for _ in 0..token_count {
        let binding = if reader.bool()? {
            Some(reader.usize()?)
        } else {
            None
        };
        let text = reader.string()?;
        let kind = intern_node_kind(reader.str_ref()?);
        let start = reader.usize()?;
        let end = reader.usize()?;
        let tok_line = reader.usize()?;
        let tok_end_line = reader.usize()?;
        let tok_column = reader.usize()?;
        tokens.push(Token {
            binding,
            text,
            kind,
            start,
            end,
            line: tok_line,
            end_line: tok_end_line,
            column: tok_column,
        });
    }
    let shape_count = reader.usize()?;
    let mut shape = Vec::with_capacity(shape_count.min(16384));
    for _ in 0..shape_count {
        shape.push(intern_node_kind(reader.str_ref()?));
    }
    let blockers = reader.strings()?;
    Some(Function {
        fingerprint,
        semantic,
        operators,
        data_only,
        name,
        static_method,
        line,
        end_line,
        column,
        tokens,
        shape,
        blockers,
    })
}

#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    fn byte(&mut self, value: u8) {
        self.bytes.push(value);
    }

    fn bool(&mut self, value: bool) {
        self.byte(u8::from(value));
    }

    fn usize(&mut self, value: usize) {
        let raw = u64::try_from(value).unwrap_or(u64::MAX);
        self.bytes.extend_from_slice(&raw.to_le_bytes());
    }

    fn str(&mut self, value: &str) {
        self.usize(value.len());
        self.bytes.extend_from_slice(value.as_bytes());
    }

    fn strings(&mut self, values: &[String]) {
        self.usize(values.len());
        for value in values {
            self.str(value);
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    cursor: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Option<u8> {
        let &value = self.bytes.get(self.cursor)?;
        self.cursor += 1;
        Some(value)
    }

    fn bool(&mut self) -> Option<bool> {
        Some(self.byte()? != 0)
    }

    fn usize(&mut self) -> Option<usize> {
        let slice = self.bytes.get(self.cursor..self.cursor + 8)?;
        self.cursor += 8;
        let mut raw = [0_u8; 8];
        raw.copy_from_slice(slice);
        usize::try_from(u64::from_le_bytes(raw)).ok()
    }

    fn str_ref(&mut self) -> Option<&'a str> {
        let len = self.usize()?;
        let slice = self.bytes.get(self.cursor..self.cursor + len)?;
        self.cursor += len;
        std::str::from_utf8(slice).ok()
    }

    fn string(&mut self) -> Option<String> {
        self.str_ref().map(str::to_owned)
    }

    fn strings(&mut self) -> Option<Vec<String>> {
        let count = self.usize()?;
        let mut out = Vec::with_capacity(count.min(4096));
        for _ in 0..count {
            out.push(self.string()?);
        }
        Some(out)
    }
}

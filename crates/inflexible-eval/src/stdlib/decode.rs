//! `json::decode` and `resource::decode`: reading a document into a value of the type the
//! compiler inferred at the call (decision 0024).
//!
//! The type checker records, for each call, a [`Decoder`]: the shape of the type, with the
//! fields of every project type in it. The interpreter reads it here. A type of another module
//! is read by that module's conversion (`fromJson` or `fromResource`), which `decode` calls, so
//! every module validates its own values. Errors are `Err(message)` values naming the path of
//! the part of the document that could not be read.

use imbl::OrdMap;
use num_traits::ToPrimitive;

use super::document::{self, View};
use super::{date, entry, instant, time, zone};
use crate::fatal::Fatal;
use crate::ir::{DecodeCtor, Decoder, Shape, TextKind};
use crate::native::{Context, NativeModule};
use crate::value::Value;

/// The registered function of `decode` and `resource::load`: the interpreter handles both
/// before they are called (`decode` needs the call site, `load` is replaced by the compiler).
pub(crate) fn unreachable(_: &mut dyn Context, _: Vec<Value>) -> Result<Value, Fatal> {
    Err(Fatal::type_error(
        "decode and load are resolved before the program runs",
    ))
}

/// Reads `doc` as the root type of `decoder`: `Ok(value)` or `Err(message)` as a `Result`.
pub(crate) fn decode(
    ctx: &mut dyn Context,
    decoder: &Decoder,
    doc: &Value,
) -> Result<Value, Fatal> {
    let mut reader = Reader {
        ctx,
        decoder,
        path: document::path_of(doc).to_string(),
    };
    Ok(match reader.read(&decoder.root, doc)? {
        Ok(value) => Value::ok(value),
        Err(message) => Value::err(Value::string(message)),
    })
}

/// A value read, or the message of why the document does not fit.
type Read = Result<Value, String>;

struct Reader<'a> {
    ctx: &'a mut dyn Context,
    decoder: &'a Decoder,
    /// The path of the part of the document being read.
    path: String,
}

impl Reader<'_> {
    fn expected(&self, what: &str, doc: &Value) -> String {
        document::expected(what, &self.path, doc)
    }

    /// Reads `doc` as `shape`. The outer `Result` is for fatal errors, the inner one for
    /// documents that do not fit.
    fn read(&mut self, shape: &Shape, doc: &Value) -> Result<Read, Fatal> {
        let view = document::view(doc)?;
        match shape {
            Shape::Bool => Ok(match view {
                View::Bool(value) => Ok(Value::bool(value)),
                _ => Err(self.expected("Bool", doc)),
            }),
            Shape::Int => Ok(match view {
                View::Int(value) => Ok(value.clone()),
                _ => Err(self.expected("Int", doc)),
            }),
            Shape::Float => Ok(match view {
                View::Float(x) => Ok(Value::Float(x)),
                View::Int(n) => match n.as_int()?.to_f64().filter(|x| x.is_finite()) {
                    Some(x) => Ok(Value::Float(x)),
                    None => Err(format!(
                        "the Int{} is too large for a Float",
                        document::at_text(&self.path)
                    )),
                },
                _ => Err(self.expected("Float", doc)),
            }),
            Shape::String => Ok(match view {
                View::String(value) => Ok(value.clone()),
                _ => Err(self.expected("String", doc)),
            }),
            Shape::List(item) => {
                let View::List(items) = view else {
                    return Ok(Err(self.expected("List", doc)));
                };
                let mut values = imbl::Vector::new();
                for (index, element) in items.iter().enumerate() {
                    let saved = self.push_index(index);
                    let read = self.read(item, element);
                    self.path.truncate(saved);
                    match read? {
                        Ok(value) => values.push_back(value),
                        Err(message) => return Ok(Err(message)),
                    }
                }
                Ok(Ok(Value::List(values)))
            }
            Shape::Option(inner) => match view {
                View::Null => Ok(Ok(Value::none())),
                _ => Ok(self.read(inner, doc)?.map(Value::some)),
            },
            Shape::Dict(inner) => {
                let View::Object(entries) = view else {
                    return Ok(Err(self.expected("Object", doc)));
                };
                let mut map = OrdMap::new();
                for item in entries {
                    let (key, value) = entry::parts(item)?;
                    let saved = self.push_key(key.as_str()?);
                    let read = self.read(inner, value);
                    self.path.truncate(saved);
                    match read? {
                        Ok(read) => {
                            map.insert(key.clone(), read);
                        }
                        Err(message) => return Ok(Err(message)),
                    }
                }
                Ok(Ok(Value::Dict(map)))
            }
            Shape::Document => Ok(Ok(doc.clone())),
            Shape::Text(kind) => self.text(*kind, doc, view),
            Shape::Named(index) => self.named(*index, doc, view),
            Shape::Foreign {
                function,
                type_name,
            } => {
                let part = document::at_path(doc, &self.path);
                match self.ctx.call_function(*function, vec![part])?.as_result()? {
                    Ok(value) => Ok(Ok(value.clone())),
                    Err(message) => {
                        let message = message.as_str()?;
                        Ok(Err(if self.path.is_empty() {
                            message.to_string()
                        } else {
                            format!("{message} (reading `{type_name}` at `{}`)", self.path)
                        }))
                    }
                }
            }
        }
    }

    fn push_key(&mut self, key: &str) -> usize {
        let saved = self.path.len();
        if !self.path.is_empty() {
            self.path.push('.');
        }
        self.path.push_str(key);
        saved
    }

    fn push_index(&mut self, index: usize) -> usize {
        let saved = self.path.len();
        self.path.push_str(&format!("[{index}]"));
        saved
    }

    /// A date, time, instant or zone, read from text by the parser of its module.
    fn text(&mut self, kind: TextKind, doc: &Value, view: View) -> Result<Read, Fatal> {
        let View::String(text) = view else {
            return Ok(Err(self.expected("String", doc)));
        };
        let (name, module, function): (&str, &NativeModule, &str) = match kind {
            TextKind::Date => ("Date", &date::MODULE, "fromString"),
            TextKind::Time => ("Time", &time::MODULE, "fromString"),
            TextKind::Instant => ("Instant", &instant::MODULE, "fromString"),
            TextKind::Zone => ("Zone", &zone::MODULE, "fromString"),
        };
        let parse = module
            .function(function)
            .ok_or_else(|| Fatal::type_error("a date type has a parser"))?;
        let result = (parse.function)(self.ctx, vec![text.clone()])?;
        Ok(match result.as_result()? {
            Ok(value) => Ok(value.clone()),
            Err(message) => Err(format!(
                "invalid {name}{}: {}",
                document::at_text(&self.path),
                message.as_str()?
            )),
        })
    }

    /// A record (one constructor) from an object, or a sum type from the name of a case or an
    /// object with a `type` field.
    fn named(&mut self, index: usize, doc: &Value, view: View) -> Result<Read, Fatal> {
        let decoder = self.decoder;
        let ty = &decoder.types[index];
        if let [ctor] = ty.constructors.as_slice() {
            let View::Object(entries) = view else {
                return Ok(Err(self.expected("Object", doc)));
            };
            return self.fields(&ty.name, ctor, entries);
        }
        match view {
            View::String(text) => {
                let name = text.as_str()?;
                match ty.constructors.iter().find(|c| c.name == name) {
                    Some(ctor) if ctor.fields.is_empty() => {
                        Ok(Ok(Value::data(&ty.name, &ctor.name, &[], Vec::new())))
                    }
                    Some(ctor) => Ok(Err(format!(
                        "`{}` has fields{}: write an object, {{\"type\": \"{}\", ...}}",
                        ctor.name,
                        document::at_text(&self.path),
                        ctor.name
                    ))),
                    None => Ok(Err(self.unknown_case(&ty.name, &ty.constructors, name))),
                }
            }
            View::Object(entries) => {
                let Some(tag) = document::lookup(entries, "type")? else {
                    return Ok(Err(document::missing_field("type", &self.path)));
                };
                let View::String(tag) = document::view(tag)? else {
                    let saved = self.push_key("type");
                    let message = self.expected("String", tag);
                    self.path.truncate(saved);
                    return Ok(Err(message));
                };
                let name = tag.as_str()?;
                match ty.constructors.iter().find(|c| c.name == name) {
                    Some(ctor) => self.fields(&ty.name, ctor, entries),
                    None => Ok(Err(self.unknown_case(&ty.name, &ty.constructors, name))),
                }
            }
            _ => Ok(Err(self.expected("String or Object", doc))),
        }
    }

    fn unknown_case(&self, type_name: &str, cases: &[DecodeCtor], found: &str) -> String {
        let names: Vec<String> = cases.iter().map(|c| format!("`{}`", c.name)).collect();
        format!(
            "unknown case `{found}` of {type_name}{}: expected {}",
            document::at_text(&self.path),
            names.join(", ")
        )
    }

    /// The fields of a constructor, from the entries of an object.
    fn fields(
        &mut self,
        type_name: &str,
        ctor: &DecodeCtor,
        entries: &imbl::Vector<Value>,
    ) -> Result<Read, Fatal> {
        let mut values = Vec::new();
        for (name, shape) in &ctor.fields {
            match document::lookup(entries, name)? {
                Some(value) => {
                    let saved = self.push_key(name);
                    let read = self.read(shape, value);
                    self.path.truncate(saved);
                    match read? {
                        Ok(value) => values.push(value),
                        Err(message) => return Ok(Err(message)),
                    }
                }
                None if matches!(shape, Shape::Option(_)) => values.push(Value::none()),
                None => return Ok(Err(document::missing_field(name, &self.path))),
            }
        }
        let names: Vec<&str> = ctor.fields.iter().map(|(name, _)| name.as_str()).collect();
        Ok(Ok(Value::data(type_name, &ctor.name, &names, values)))
    }
}

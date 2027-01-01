use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

pub const MOST_SCHEMA_BYTES: usize = 16 * 1024 * 1024;
pub const MOST_SCHEMA_ENTRIES: usize = 200_000;
const MOST_WRAPPERS: usize = 16;
const OF_THE_INTROSPECTION: &str = "__";

pub const INTROSPECTION_OPERATION: &str = "IntrospectionQuery";

pub const INTROSPECTION_QUERY: &str = "query IntrospectionQuery {
  __schema {
    queryType { name }
    mutationType { name }
    subscriptionType { name }
    types { ...FullType }
  }
}

fragment FullType on __Type {
  kind
  name
  description
  fields(includeDeprecated: true) {
    name
    description
    args { ...InputValue }
    type { ...TypeRef }
    isDeprecated
    deprecationReason
  }
  inputFields { ...InputValue }
  enumValues(includeDeprecated: true) {
    name
    description
    isDeprecated
    deprecationReason
  }
  possibleTypes { name }
}

fragment InputValue on __InputValue {
  name
  description
  type { ...TypeRef }
  defaultValue
}

fragment TypeRef on __Type {
  kind
  name
  ofType {
    kind
    name
    ofType {
      kind
      name
      ofType {
        kind
        name
        ofType {
          kind
          name
          ofType {
            kind
            name
            ofType {
              kind
              name
              ofType { kind name }
            }
          }
        }
      }
    }
  }
}
";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Schema {
    pub query: Option<String>,
    pub mutation: Option<String>,
    pub subscription: Option<String>,
    pub types: BTreeMap<String, SchemaType>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TypeKind {
    Scalar,
    Object,
    Interface,
    Union,
    Enum,
    InputObject,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaType {
    pub kind: TypeKind,
    pub description: String,
    pub fields: Vec<Field>,
    pub input_fields: Vec<Argument>,
    pub enum_values: Vec<EnumValue>,
    pub possible_types: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub description: String,
    pub arguments: Vec<Argument>,
    pub type_ref: TypeRef,
    pub deprecated: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Argument {
    pub name: String,
    pub description: String,
    pub type_ref: TypeRef,
    pub default: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumValue {
    pub name: String,
    pub description: String,
    pub deprecated: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeRef {
    Named(String),
    List(Box<TypeRef>),
    NonNull(Box<TypeRef>),
}

impl TypeRef {
    pub fn named(&self) -> &str {
        match self {
            Self::Named(name) => name,
            Self::List(of) | Self::NonNull(of) => of.named(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UnreadableSchema {
    #[error("the schema is too large")]
    TooLarge,
    #[error("the answer is not JSON")]
    NotJson,
    #[error("the server gave no schema: {0}")]
    Refused(String),
    #[error("the answer holds no schema")]
    NotASchema,
}

impl Schema {
    pub fn of_the_answer(answer: &[u8]) -> Result<Self, UnreadableSchema> {
        if answer.len() > MOST_SCHEMA_BYTES {
            return Err(UnreadableSchema::TooLarge);
        }
        let mut answer: Value =
            serde_json::from_slice(answer).map_err(|_| UnreadableSchema::NotJson)?;
        let written = answer
            .pointer_mut("/data/__schema")
            .map(Value::take)
            .filter(|schema| !schema.is_null());
        let Some(written) = written else {
            return Err(refusal(&answer));
        };
        let written = RawSchema::deserialize(written).map_err(|_| UnreadableSchema::NotASchema)?;
        written.read()
    }

    pub fn what_can_stand(&self, query: &str, at: usize) -> Vec<Suggestion> {
        let at = (0..=at.min(query.len()))
            .rev()
            .find(|&at| query.is_char_boundary(at));
        let Some(tokens) = at.and_then(|at| tokens_before(&query[..at])) else {
            return Vec::new();
        };
        let mut place = Place::new(self);
        for index in 0..tokens.len() {
            place.read(&tokens[..=index]);
        }
        place.what_can_stand(&tokens)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token<'q> {
    Name(&'q str),
    Punctuator(char),
    Literal,
    Spread,
}

fn is_of_a_name(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || letter == '_'
}

fn tokens_before(text: &str) -> Option<Vec<Token<'_>>> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let (token, length) = if first == '#' {
            (None, rest.find('\n')?)
        } else if rest.starts_with("\"\"\"") {
            (Some(Token::Literal), block_string(rest)?)
        } else if first == '"' {
            (Some(Token::Literal), string(rest)?)
        } else if rest.starts_with("...") {
            (Some(Token::Spread), 3)
        } else if is_of_a_name(first) || first == '-' {
            let is_a_number = first.is_ascii_digit() || first == '-';
            let goes_on =
                |letter| is_of_a_name(letter) || is_a_number && matches!(letter, '.' | '+' | '-');
            let length = rest[1..]
                .find(|letter| !goes_on(letter))
                .map_or(rest.len(), |length| length + 1);
            let word = &rest[..length];
            let token = if is_a_number {
                Token::Literal
            } else {
                Token::Name(word)
            };
            (Some(token), length)
        } else if rest.starts_with("{{") {
            (Some(Token::Literal), rest.find("}}")? + 2)
        } else if "{}()[]:!$@=|&".contains(first) {
            (Some(Token::Punctuator(first)), 1)
        } else {
            (None, first.len_utf8())
        };
        tokens.extend(token);
        rest = &rest[length..];
    }
    if text.ends_with(is_of_a_name) {
        tokens.pop();
    }
    Some(tokens)
}

fn block_string(text: &str) -> Option<usize> {
    let mut from = 3;
    loop {
        let end = from + text[from..].find("\"\"\"")?;
        if !text[..end].ends_with('\\') {
            return Some(end + 3);
        }
        from = end + 3;
    }
}

fn string(text: &str) -> Option<usize> {
    let mut is_escaped = false;
    for (place, letter) in text.char_indices().skip(1) {
        match letter {
            '\n' => return Some(place),
            '"' if !is_escaped => return Some(place + 1),
            _ => is_escaped = letter == '\\' && !is_escaped,
        }
    }
    None
}

enum Frame<'s, 'q> {
    Selection {
        of: Option<&'s str>,
        field: Option<&'s Field>,
    },
    Entries {
        entries: &'s [Argument],
        used: Vec<&'q str>,
        value_of: Option<Option<&'s TypeRef>>,
    },
    List {
        of: Option<&'s TypeRef>,
    },
    Skipped,
}

fn item_of(type_ref: &TypeRef) -> &TypeRef {
    match type_ref {
        TypeRef::NonNull(of) => item_of(of),
        TypeRef::List(of) => of,
        TypeRef::Named(_) => type_ref,
    }
}

struct Place<'s, 'q> {
    schema: &'s Schema,
    frames: Vec<Frame<'s, 'q>>,
    next_selection: Option<Option<&'s str>>,
}

impl<'s, 'q> Place<'s, 'q> {
    fn new(schema: &'s Schema) -> Self {
        Self {
            schema,
            frames: Vec::new(),
            next_selection: None,
        }
    }

    fn kind_of(&self, name: &str) -> Option<&'s SchemaType> {
        self.schema.types.get(name)
    }

    fn name_of(&self, name: &str) -> Option<&'s str> {
        let found = self.schema.types.get_key_value(name);
        found.map(|(name, _)| name.as_str())
    }

    fn entries_of(&self, type_ref: Option<&TypeRef>) -> Frame<'s, 'q> {
        let found = type_ref.and_then(|type_ref| self.kind_of(type_ref.named()));
        Frame::Entries {
            entries: found.map_or(&[], |found| &found.input_fields),
            used: Vec::new(),
            value_of: None,
        }
    }

    fn read(&mut self, read: &[Token<'q>]) {
        let Some((&token, before)) = read.split_last() else {
            return;
        };
        let last = before.last().copied();
        let last_but_one = before.iter().rev().nth(1).copied();
        let is_of_a_directive =
            last == Some(Token::Punctuator('@')) || last_but_one == Some(Token::Punctuator('@'));
        match self.frames.last_mut() {
            None => self.read_outside(token, last),
            Some(Frame::Selection { .. }) => match token {
                Token::Punctuator('(') if is_of_a_directive => self.frames.push(Frame::Skipped),
                Token::Name(_) if last == Some(Token::Punctuator('@')) => {}
                _ => self.read_selection(token, last, last_but_one),
            },
            Some(Frame::Entries { used, value_of, .. }) => match (token, *value_of) {
                (Token::Punctuator(')' | '}'), _) => {
                    self.frames.pop();
                }
                (Token::Name(name), None) => used.push(name),
                (Token::Literal, None) => used.push(""),
                (Token::Punctuator(':'), None) => {
                    self.expect_a_value();
                }
                (Token::Name(_) | Token::Literal, Some(_)) => *value_of = None,
                (Token::Punctuator('{'), Some(of)) => {
                    *value_of = None;
                    let inside = self.entries_of(of);
                    self.frames.push(inside);
                }
                (Token::Punctuator('['), Some(of)) => {
                    *value_of = None;
                    self.frames.push(Frame::List {
                        of: of.map(item_of),
                    });
                }
                _ => {}
            },
            Some(Frame::List { of }) => {
                let of = *of;
                match token {
                    Token::Punctuator('{') => {
                        let inside = self.entries_of(of);
                        self.frames.push(inside);
                    }
                    Token::Punctuator('[') => self.frames.push(Frame::List {
                        of: of.map(item_of),
                    }),
                    Token::Punctuator(']') => {
                        self.frames.pop();
                    }
                    _ => {}
                }
            }
            Some(Frame::Skipped) => match token {
                Token::Punctuator('(') => self.frames.push(Frame::Skipped),
                Token::Punctuator(')') => {
                    self.frames.pop();
                }
                _ => {}
            },
        }
    }

    fn expect_a_value(&mut self) {
        let Some(Frame::Entries {
            entries,
            used,
            value_of,
        }) = self.frames.last_mut()
        else {
            return;
        };
        let entries: &'s [Argument] = entries;
        let found = used
            .last()
            .and_then(|name| entries.iter().find(|entry| entry.name == *name));
        *value_of = Some(found.map(|entry| &entry.type_ref));
    }

    fn read_outside(&mut self, token: Token<'q>, last: Option<Token<'q>>) {
        let schema = self.schema;
        match token {
            Token::Name(name) if last == Some(Token::Name("on")) => {
                self.next_selection = Some(self.name_of(name));
            }
            Token::Name(word) if self.next_selection.is_none() => {
                let root = match word {
                    "query" => &schema.query,
                    "mutation" => &schema.mutation,
                    "subscription" => &schema.subscription,
                    _ => return,
                };
                self.next_selection = Some(root.as_deref());
            }
            Token::Punctuator('(') => self.frames.push(Frame::Skipped),
            Token::Punctuator('{') => {
                let of = self.next_selection.take();
                let of = of.unwrap_or(schema.query.as_deref());
                self.frames.push(Frame::Selection { of, field: None });
            }
            _ => {}
        }
    }

    fn read_selection(
        &mut self,
        token: Token<'q>,
        last: Option<Token<'q>>,
        last_but_one: Option<Token<'q>>,
    ) {
        let Some(&mut Frame::Selection { of, ref mut field }) = self.frames.last_mut() else {
            return;
        };
        match token {
            Token::Punctuator('}') => {
                self.frames.pop();
            }
            Token::Punctuator('{') => {
                let next = self.next_selection.take();
                let of_the_field = field.map(|field| field.type_ref.named());
                let of = next.unwrap_or_else(|| of_the_field.and_then(|name| self.name_of(name)));
                self.frames.push(Frame::Selection { of, field: None });
            }
            Token::Punctuator('(') => {
                let entries = field.map_or(&[][..], |field| &field.arguments);
                self.frames.push(Frame::Entries {
                    entries,
                    used: Vec::new(),
                    value_of: None,
                });
            }
            Token::Literal => {
                *field = None;
                self.next_selection = None;
            }
            Token::Spread => {
                *field = None;
                self.next_selection = Some(of);
            }
            Token::Name("on") if last == Some(Token::Spread) => {}
            Token::Name(_) if last == Some(Token::Spread) => self.next_selection = None,
            Token::Name(name)
                if last == Some(Token::Name("on")) && last_but_one == Some(Token::Spread) =>
            {
                self.next_selection = Some(self.name_of(name));
            }
            Token::Name(name) => {
                let found = of.and_then(|of| self.schema.types.get(of));
                *field = found.and_then(|of| of.fields.iter().find(|field| field.name == name));
                self.next_selection = None;
            }
            _ => {}
        }
    }

    fn what_can_stand(&self, tokens: &[Token<'q>]) -> Vec<Suggestion> {
        let last = tokens.last().copied();
        if matches!(last, Some(Token::Punctuator('$' | '@'))) {
            return Vec::new();
        }
        let is_after_on = last == Some(Token::Name("on"));
        match self.frames.last() {
            None if is_after_on => self.composite_types(None),
            Some(&Frame::Selection { of, .. }) => {
                let last_but_one = tokens.iter().rev().nth(1).copied();
                if is_after_on && last_but_one == Some(Token::Spread) {
                    self.composite_types(of)
                } else if last == Some(Token::Spread) {
                    Vec::new()
                } else {
                    self.fields_of(of)
                }
            }
            Some(Frame::Entries {
                value_of: Some(of), ..
            })
            | Some(Frame::List { of }) => self.values_of(*of),
            Some(Frame::Entries { entries, used, .. }) => {
                let kind = if self.frames.iter().rev().nth(1).is_some_and(is_a_selection) {
                    SuggestionKind::Argument
                } else {
                    SuggestionKind::InputField
                };
                let unused = entries
                    .iter()
                    .filter(|entry| !used.contains(&entry.name.as_str()));
                unused
                    .map(|entry| Suggestion {
                        kind,
                        name: entry.name.clone(),
                        type_ref: Some(entry.type_ref.clone()),
                        description: entry.description.clone(),
                        deprecated: None,
                    })
                    .collect()
            }
            None | Some(Frame::Skipped) => Vec::new(),
        }
    }

    fn fields_of(&self, of: Option<&str>) -> Vec<Suggestion> {
        let found = of.and_then(|of| self.kind_of(of));
        let fields = found.into_iter().flat_map(|found| &found.fields);
        fields
            .map(|field| Suggestion {
                kind: SuggestionKind::Field,
                name: field.name.clone(),
                type_ref: Some(field.type_ref.clone()),
                description: field.description.clone(),
                deprecated: field.deprecated.clone(),
            })
            .collect()
    }

    fn values_of(&self, of: Option<&TypeRef>) -> Vec<Suggestion> {
        let Some(name) = of.map(TypeRef::named) else {
            return Vec::new();
        };
        if name == "Boolean" {
            let word = |name| named_only(SuggestionKind::Boolean, name);
            return vec![word("true"), word("false")];
        }
        let found = self.kind_of(name);
        let values = found.into_iter().flat_map(|found| &found.enum_values);
        values
            .map(|value| Suggestion {
                kind: SuggestionKind::EnumValue,
                name: value.name.clone(),
                type_ref: None,
                description: value.description.clone(),
                deprecated: value.deprecated.clone(),
            })
            .collect()
    }

    fn composite_types(&self, within: Option<&str>) -> Vec<Suggestion> {
        let within = within.and_then(|name| Some((name, self.kind_of(name)?)));
        let is_possible = |name: &str| match within {
            None => true,
            Some((_, of)) if !of.possible_types.is_empty() => {
                of.possible_types.iter().any(|possible| possible == name)
            }
            Some((of, _)) => of == name,
        };
        let composite = self.schema.types.iter().filter(|(name, of)| {
            let is_composite = matches!(
                of.kind,
                TypeKind::Object | TypeKind::Interface | TypeKind::Union
            );
            is_composite && is_possible(name)
        });
        composite
            .map(|(name, of)| Suggestion {
                description: of.description.clone(),
                ..named_only(SuggestionKind::Type, name)
            })
            .collect()
    }
}

fn is_a_selection(frame: &Frame<'_, '_>) -> bool {
    matches!(frame, Frame::Selection { .. })
}

fn named_only(kind: SuggestionKind, name: &str) -> Suggestion {
    Suggestion {
        kind,
        name: name.to_owned(),
        type_ref: None,
        description: String::new(),
        deprecated: None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionKind {
    Field,
    Argument,
    InputField,
    EnumValue,
    Boolean,
    Type,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub kind: SuggestionKind,
    pub name: String,
    pub type_ref: Option<TypeRef>,
    pub description: String,
    pub deprecated: Option<String>,
}

fn refusal(answer: &Value) -> UnreadableSchema {
    let message = answer
        .pointer("/errors/0/message")
        .or_else(|| answer.pointer("/message"))
        .and_then(Value::as_str);
    match message {
        Some(message) => UnreadableSchema::Refused(message.to_owned()),
        None => UnreadableSchema::NotASchema,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSchema {
    query_type: Option<RawName>,
    mutation_type: Option<RawName>,
    subscription_type: Option<RawName>,
    types: Vec<RawType>,
}

#[derive(Deserialize)]
struct RawName {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawType {
    kind: TypeKind,
    name: String,
    description: Option<String>,
    fields: Option<Vec<RawField>>,
    input_fields: Option<Vec<RawInput>>,
    enum_values: Option<Vec<RawEnumValue>>,
    possible_types: Option<Vec<RawName>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawField {
    name: String,
    description: Option<String>,
    args: Option<Vec<RawInput>>,
    r#type: RawTypeRef,
    #[serde(default)]
    is_deprecated: bool,
    deprecation_reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawInput {
    name: String,
    description: Option<String>,
    r#type: RawTypeRef,
    default_value: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEnumValue {
    name: String,
    description: Option<String>,
    #[serde(default)]
    is_deprecated: bool,
    deprecation_reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTypeRef {
    kind: String,
    name: Option<String>,
    of_type: Option<Box<RawTypeRef>>,
}

impl RawTypeRef {
    fn read(self, wrappers: usize) -> Result<TypeRef, UnreadableSchema> {
        if wrappers > MOST_WRAPPERS {
            return Err(UnreadableSchema::NotASchema);
        }
        let inner = |of: Option<Box<Self>>| {
            let of = of.ok_or(UnreadableSchema::NotASchema)?;
            Ok(Box::new(of.read(wrappers + 1)?))
        };
        match self.kind.as_str() {
            "LIST" => Ok(TypeRef::List(inner(self.of_type)?)),
            "NON_NULL" => Ok(TypeRef::NonNull(inner(self.of_type)?)),
            _ => self
                .name
                .map(TypeRef::Named)
                .ok_or(UnreadableSchema::NotASchema),
        }
    }
}

struct Room(usize);

impl Room {
    fn take<T, R>(
        &mut self,
        list: Option<Vec<T>>,
        mut read: impl FnMut(&mut Self, T) -> Result<R, UnreadableSchema>,
    ) -> Result<Vec<R>, UnreadableSchema> {
        let list = list.unwrap_or_default();
        self.0 = self
            .0
            .checked_sub(list.len())
            .ok_or(UnreadableSchema::TooLarge)?;
        list.into_iter().map(|one| read(self, one)).collect()
    }
}

fn reason(is_deprecated: bool, reason: Option<String>) -> Option<String> {
    is_deprecated.then(|| reason.unwrap_or_default())
}

fn argument(_: &mut Room, raw: RawInput) -> Result<Argument, UnreadableSchema> {
    Ok(Argument {
        name: raw.name,
        description: raw.description.unwrap_or_default(),
        type_ref: raw.r#type.read(0)?,
        default: raw.default_value,
    })
}

fn field(room: &mut Room, raw: RawField) -> Result<Field, UnreadableSchema> {
    Ok(Field {
        name: raw.name,
        description: raw.description.unwrap_or_default(),
        arguments: room.take(raw.args, argument)?,
        type_ref: raw.r#type.read(0)?,
        deprecated: reason(raw.is_deprecated, raw.deprecation_reason),
    })
}

fn enum_value(_: &mut Room, raw: RawEnumValue) -> Result<EnumValue, UnreadableSchema> {
    Ok(EnumValue {
        name: raw.name,
        description: raw.description.unwrap_or_default(),
        deprecated: reason(raw.is_deprecated, raw.deprecation_reason),
    })
}

fn schema_type(room: &mut Room, raw: RawType) -> Result<(String, SchemaType), UnreadableSchema> {
    let read = SchemaType {
        kind: raw.kind,
        description: raw.description.unwrap_or_default(),
        fields: room.take(raw.fields, field)?,
        input_fields: room.take(raw.input_fields, argument)?,
        enum_values: room.take(raw.enum_values, enum_value)?,
        possible_types: room.take(raw.possible_types, |_, one| Ok(one.name))?,
    };
    Ok((raw.name, read))
}

impl RawSchema {
    fn read(self) -> Result<Schema, UnreadableSchema> {
        let mut room = Room(MOST_SCHEMA_ENTRIES);
        let mut types = self.types;
        types.retain(|one| !one.name.starts_with(OF_THE_INTROSPECTION));
        let name = |root: Option<RawName>| root.map(|root| root.name);
        Ok(Schema {
            query: name(self.query_type),
            mutation: name(self.mutation_type),
            subscription: name(self.subscription_type),
            types: room.take(Some(types), schema_type)?.into_iter().collect(),
        })
    }
}

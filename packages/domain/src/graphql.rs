use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

pub const MOST_SCHEMA_BYTES: usize = 16 * 1024 * 1024;
pub const MOST_SCHEMA_ENTRIES: usize = 200_000;
const MOST_WRAPPERS: usize = 16;
const MOST_MESSAGE_CHARS: usize = 300;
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
}

fn refusal(answer: &Value) -> UnreadableSchema {
    let message = answer
        .pointer("/errors/0/message")
        .or_else(|| answer.pointer("/message"))
        .and_then(Value::as_str);
    match message {
        Some(message) => {
            UnreadableSchema::Refused(message.chars().take(MOST_MESSAGE_CHARS).collect())
        }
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

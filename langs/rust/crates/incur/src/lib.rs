#![doc = include_str!("../README.md")]

mod body;
mod cli;
mod command;
pub mod completions;
mod convert;
mod derive;
mod elicit;
mod errors;
mod execute;
mod features;
mod fetch;
pub mod filter;
pub mod formatter;
pub mod help;
mod hooks;
mod js;
pub mod json;
mod machine;
pub mod mcp;
mod modern;
pub mod openapi;
pub mod parser;
mod remote;
mod reserved;
pub mod schema;
mod server;
pub mod skill;
mod sync;
mod tokens;
mod toon;
pub mod update;
mod url;
mod yaml;

pub use body::Body;
pub use cli::{BannerMode, Cli, Config, Io, Stdin};
pub use command::{
    Command, Context, HandlerOutput, Input, IntoOutcome, MaybeFuture, MiddlewareContext, Next,
    Outcome, OutputPolicy, Result, Transport, Vars, marker, ok, stream,
};
pub use derive::Parser;
pub use elicit::{Action, Elicit, Elicited};
pub use errors::{Cta, CtaBlock, Error, FieldError};
pub use fetch::{Fetch, FetchCommand};
pub use formatter::Format;
pub use hooks::{Answer, Failure, Missing, MissingField, Success, Suggestion, Suggestions};
pub use incur_macros::{Parser, Schema};
pub use mcp::Mcp;
pub use openapi::Openapi;
pub use remote::McpSource;
pub use schema::Schema;
pub use sync::SkillSync;
pub use update::Update;

#[doc(hidden)]
pub mod __private {
    //! Support code for the derive macros.

    pub use crate::derive::{Fields, Leaf, Meta, Node, Run, leaf};
    pub use crate::reserved::{Names, check};

    use crate::schema::Type;

    /// Coerces a positional argument of a number kind, which the command line passes as a
    /// string.
    pub fn positional(ty: Type) -> Type {
        match ty.kind {
            crate::schema::Kind::Integer { .. } | crate::schema::Kind::Number { .. } => ty.coerce(),
            _ => ty,
        }
    }

    /// Returns the fields of a flattened type. `optional` makes each field optional without a
    /// default, for an `Option` of the type, so it stays absent unless passed. `options` is for
    /// a command's options: fields are named in camelCase, as the options a command declares
    /// inline are, and required flags and lists get `false` and empty defaults.
    pub fn flatten(schema: &Type, optional: bool, options: bool) -> Vec<crate::schema::Field> {
        schema
            .fields()
            .iter()
            .cloned()
            .map(|mut field| {
                if options {
                    field.name = crate::derive::option_name(&field.name);
                }
                field.map(|mut ty| {
                    if optional {
                        ty.default = None;
                        return ty.optional();
                    }
                    if options && ty.default.is_none() && !ty.optional {
                        match ty.kind {
                            crate::schema::Kind::Boolean => return ty.default_value(false.into()),
                            crate::schema::Kind::Array { .. } => {
                                return ty.default_value(serde_json::Value::Array(Vec::new()));
                            }
                            _ => {}
                        }
                    }
                    ty
                })
            })
            .collect()
    }

    /// Applies a serialized default to a field schema. `null` defaults, such as `None`, are
    /// ignored.
    pub fn default<T: serde::Serialize>(ty: Type, value: &T) -> Type {
        match serde_json::to_value(value) {
            Ok(serde_json::Value::Null) | Err(_) => ty,
            Ok(value) => ty.default_value(value),
        }
    }
}

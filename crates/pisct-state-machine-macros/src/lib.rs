#![forbid(unsafe_code)]

extern crate proc_macro;

mod ast;
mod expand;
mod parse;
mod validate;

use proc_macro::TokenStream;
use syn::parse_macro_input;

/// Define one closed, statically validated PISCT state-machine program.
///
/// The input is exactly one public module containing closed value declarations,
/// input and derived relations, and rules. Rules may be grouped in nested
/// modules. The complete token tree is compiled as one unit so relation
/// ownership, types, range restriction, recursion, negation, and aggregates are
/// rejected at the authored span rather than deferred to runtime.
///
/// The generated module contains a `Program` marker and `Machine`, `Snapshot`,
/// and `Delta` aliases. Every authored relation named `relation_name` becomes a
/// `relation_name` module containing typed `Row`, `Pattern`, and `Relation`
/// items. Declared newtypes, records, and enums become public ordered Rust value
/// types in the program module. The marker exposes only a borrowed, immutable
/// program image embedded in the downstream binary; generated code has no
/// runtime rule-construction or replacement path.
#[proc_macro]
pub fn program(input: TokenStream) -> TokenStream {
    let authored = parse_macro_input!(input as ast::AuthoredProgram);
    match validate::validate(authored) {
        Ok(program) => expand::expand(&program).into(),
        Err(error) => error.into_compile_error().into(),
    }
}

use proc_macro2::TokenStream;
use quote::{format_ident, quote};

use crate::ast::{ComparisonOperator, RelationOwnership};
use crate::validate::{
    AggregateKind, ConstantValue, ResolvedAtom, ResolvedLiteral, ResolvedTerm, ResolvedType,
    ValidatedField, ValidatedProgram, ValidatedRelation, ValidatedRule, ValidatedType,
    ValidatedTypeKind,
};

pub(crate) fn expand(program: &ValidatedProgram) -> TokenStream {
    let visibility = &program.visibility;
    let module = &program.name;
    let program_identity = &program.identity;
    let value_declarations = program.types.iter().map(expand_value_declaration);
    let relation_declarations = program.relations.iter().map(expand_relation);
    let type_images = program
        .types
        .iter()
        .map(|declaration| expand_static_type(declaration, &program.types));
    let relation_images = program
        .relations
        .iter()
        .map(|relation| expand_static_relation(relation, &program.types));
    let rule_images = program.rules.iter().map(expand_static_rule);
    let strata = program.strata.iter().map(|stratum| {
        let ids = stratum.iter();
        quote! {
            &[#(__support::RuleId::new(#ids)),*]
        }
    });

    quote! {
        #visibility mod #module {
            use ::pisct_state_machine::__macro_support as __support;

            #(#value_declarations)*
            #(#relation_declarations)*

            #[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
            pub struct Program;

            impl __support::Program for Program {
                const IMAGE: &'static __support::StaticProgram = &__support::StaticProgram {
                    identity: #program_identity,
                    types: &[#(#type_images),*],
                    relations: &[#(#relation_images),*],
                    rules: &[#(#rule_images),*],
                    strata: &[#(#strata),*],
                };
            }

            pub type Machine = ::pisct_state_machine::Machine<Program>;
            pub type Snapshot = ::pisct_state_machine::Snapshot<Program>;
            pub type Delta = ::pisct_state_machine::Delta<Program>;
        }
    }
}

fn expand_value_declaration(declaration: &ValidatedType) -> TokenStream {
    let name = &declaration.name;
    let identity = &declaration.identity;
    match &declaration.kind {
        ValidatedTypeKind::Newtype(inner) => {
            let inner_type = rust_type(inner, TypeScope::Program);
            let inner_schema = value_type(inner, TypeScope::Program);
            quote! {
                #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
                pub struct #name(pub #inner_type);

                impl __support::StateValue for #name {
                    fn into_value(self) -> __support::Value {
                        __support::Value::Newtype {
                            type_name: #identity.to_owned(),
                            value: ::std::boxed::Box::new(
                                <#inner_type as __support::StateValue>::into_value(self.0),
                            ),
                        }
                    }

                    fn from_value(
                        value: __support::Value,
                    ) -> ::std::result::Result<Self, __support::DecodeError> {
                        match value {
                            __support::Value::Newtype { type_name, value }
                                if type_name == #identity =>
                            {
                                <#inner_type as __support::StateValue>::from_value(*value)
                                    .map(Self)
                            }
                            found => ::std::result::Result::Err(
                                __support::DecodeError::new(#identity, found),
                            ),
                        }
                    }

                    fn value_type() -> __support::ValueType {
                        __support::ValueType::Newtype {
                            name: #identity.to_owned(),
                            inner: ::std::boxed::Box::new(#inner_schema),
                        }
                    }
                }
            }
        }
        ValidatedTypeKind::Enum(variants) => {
            let into_arms = variants.iter().enumerate().map(|(index, variant)| {
                let index = u16::try_from(index).expect("validated enum variant count");
                quote!(Self::#variant => #index)
            });
            let from_arms = variants.iter().enumerate().map(|(index, variant)| {
                let index = u16::try_from(index).expect("validated enum variant count");
                quote!(#index => ::std::result::Result::Ok(Self::#variant))
            });
            let variant_names = variants.iter().map(ToString::to_string);
            quote! {
                #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
                pub enum #name {
                    #(#variants),*
                }

                impl __support::StateValue for #name {
                    fn into_value(self) -> __support::Value {
                        let variant = match self {
                            #(#into_arms),*
                        };
                        __support::Value::Enum {
                            type_name: #identity.to_owned(),
                            variant,
                        }
                    }

                    fn from_value(
                        value: __support::Value,
                    ) -> ::std::result::Result<Self, __support::DecodeError> {
                        match value {
                            __support::Value::Enum { type_name, variant }
                                if type_name == #identity =>
                            {
                                match variant {
                                    #(#from_arms),*,
                                    _ => ::std::result::Result::Err(
                                        __support::DecodeError::new(
                                            #identity,
                                            __support::Value::Enum { type_name, variant },
                                        ),
                                    ),
                                }
                            }
                            found => ::std::result::Result::Err(
                                __support::DecodeError::new(#identity, found),
                            ),
                        }
                    }

                    fn value_type() -> __support::ValueType {
                        __support::ValueType::Enum {
                            name: #identity.to_owned(),
                            variants: ::std::vec![#(#variant_names.to_owned()),*],
                        }
                    }
                }
            }
        }
        ValidatedTypeKind::Record(fields) => expand_record(name, identity, fields),
    }
}

fn expand_record(name: &syn::Ident, identity: &str, fields: &[ValidatedField]) -> TokenStream {
    let field_names = fields.iter().map(|field| &field.name).collect::<Vec<_>>();
    let field_types = fields
        .iter()
        .map(|field| rust_type(&field.ty, TypeScope::Program))
        .collect::<Vec<_>>();
    let field_schemas = fields
        .iter()
        .map(|field| value_type(&field.ty, TypeScope::Program))
        .collect::<Vec<_>>();
    let field_name_strings = field_names.iter().map(ToString::to_string);
    let field_count = fields.len();
    quote! {
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct #name {
            #(pub #field_names: #field_types),*
        }

        impl __support::StateValue for #name {
            fn into_value(self) -> __support::Value {
                __support::Value::Record {
                    type_name: #identity.to_owned(),
                    fields: ::std::vec![
                        #(<#field_types as __support::StateValue>::into_value(self.#field_names)),*
                    ],
                }
            }

            fn from_value(
                value: __support::Value,
            ) -> ::std::result::Result<Self, __support::DecodeError> {
                match value {
                    __support::Value::Record { type_name, fields }
                        if type_name == #identity =>
                    {
                        if fields.len() != #field_count {
                            return ::std::result::Result::Err(
                                __support::DecodeError::new(
                                    #identity,
                                    __support::Value::Record { type_name, fields },
                                ),
                            );
                        }
                        let mut fields = fields.into_iter();
                        ::std::result::Result::Ok(Self {
                            #(
                                #field_names: <#field_types as __support::StateValue>::from_value(
                                    fields.next().expect("record arity was checked"),
                                )?,
                            )*
                        })
                    }
                    found => ::std::result::Result::Err(
                        __support::DecodeError::new(#identity, found),
                    ),
                }
            }

            fn value_type() -> __support::ValueType {
                __support::ValueType::Record {
                    name: #identity.to_owned(),
                    fields: ::std::vec![
                        #((#field_name_strings.to_owned(), #field_schemas)),*
                    ],
                }
            }
        }
    }
}

fn expand_relation(relation: &ValidatedRelation) -> TokenStream {
    let module = &relation.name;
    let field_names = relation
        .columns
        .iter()
        .map(|field| &field.name)
        .collect::<Vec<_>>();
    let field_types = relation
        .columns
        .iter()
        .map(|field| rust_type(&field.ty, TypeScope::Relation))
        .collect::<Vec<_>>();
    let field_count = relation.columns.len();
    let identity = &relation.identity;
    let id = relation.id;
    let marker = match relation.ownership {
        RelationOwnership::Input => quote!(__support::InputRelation),
        RelationOwnership::Derived => quote!(__support::DerivedRelation),
    };

    quote! {
        pub mod #module {
            use super::__support;

            #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
            pub struct Row {
                #(pub #field_names: #field_types),*
            }

            impl __support::StateRow for Row {
                fn into_values(self) -> ::std::vec::Vec<__support::Value> {
                    ::std::vec![
                        #(<#field_types as __support::StateValue>::into_value(self.#field_names)),*
                    ]
                }

                fn from_values(
                    values: ::std::vec::Vec<__support::Value>,
                ) -> ::std::result::Result<Self, __support::DecodeError> {
                    if values.len() != #field_count {
                        return ::std::result::Result::Err(
                            __support::DecodeError::new(
                                #identity,
                                __support::Value::Tuple(values),
                            ),
                        );
                    }
                    let mut values = values.into_iter();
                    ::std::result::Result::Ok(Self {
                        #(
                            #field_names: <#field_types as __support::StateValue>::from_value(
                                values.next().expect("relation arity was checked"),
                            )?,
                        )*
                    })
                }
            }

            #[derive(Clone, Debug, Default, Eq, PartialEq)]
            pub struct Pattern {
                #(pub #field_names: ::std::option::Option<#field_types>),*
            }

            impl __support::RelationPattern for Pattern {
                fn to_pattern(&self) -> ::std::vec::Vec<::std::option::Option<__support::Value>> {
                    ::std::vec![
                        #(
                            self.#field_names
                                .clone()
                                .map(<#field_types as __support::StateValue>::into_value)
                        ),*
                    ]
                }
            }

            #[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
            pub struct Relation;

            impl __support::Relation for Relation {
                type Program = super::Program;
                type Row = Row;
                type Pattern = Pattern;
                const ID: __support::RelationId = __support::RelationId::new(#id);
            }

            impl #marker for Relation {}
        }
    }
}

fn expand_static_type(declaration: &ValidatedType, types: &[ValidatedType]) -> TokenStream {
    let identity = &declaration.identity;
    let value_type = static_declared_value_type(declaration, types);
    quote! {
        __support::StaticType {
            identity: #identity,
            value_type: #value_type,
        }
    }
}

fn expand_static_relation(relation: &ValidatedRelation, types: &[ValidatedType]) -> TokenStream {
    let id = relation.id;
    let identity = &relation.identity;
    let name = relation.name.to_string();
    let kind = match relation.ownership {
        RelationOwnership::Input => quote!(__support::RelationKind::Input),
        RelationOwnership::Derived => quote!(__support::RelationKind::Derived),
    };
    let fields = relation.columns.iter().map(|field| {
        let field_name = field.name.to_string();
        let value_type = static_value_type(&field.ty, types);
        quote! {
            __support::StaticField {
                name: #field_name,
                value_type: #value_type,
            }
        }
    });
    quote! {
        __support::StaticRelation {
            id: __support::RelationId::new(#id),
            identity: #identity,
            name: #name,
            kind: #kind,
            fields: &[#(#fields),*],
        }
    }
}

fn expand_static_rule(rule: &ValidatedRule) -> TokenStream {
    let id = rule.id;
    let identity = &rule.identity;
    let name = &rule.name;
    let head = static_atom(&rule.head);
    let body = rule.body.iter().map(static_literal);
    let stratum = rule.stratum;
    quote! {
        __support::StaticRule {
            id: __support::RuleId::new(#id),
            identity: #identity,
            name: #name,
            head: #head,
            body: &[#(#body),*],
            stratum: #stratum,
        }
    }
}

fn static_atom(atom: &ResolvedAtom) -> TokenStream {
    let relation_id = atom.relation_id;
    let terms = atom.terms.iter().map(static_term);
    quote! {
        __support::StaticAtom {
            relation: __support::RelationId::new(#relation_id),
            terms: &[#(#terms),*],
        }
    }
}

fn static_literal(literal: &ResolvedLiteral) -> TokenStream {
    match literal {
        ResolvedLiteral::Positive(value) => {
            let value = static_atom(value);
            quote!(__support::StaticLiteral::Positive(#value))
        }
        ResolvedLiteral::Negative(value) => {
            let value = static_atom(value);
            quote!(__support::StaticLiteral::Negative(#value))
        }
        ResolvedLiteral::Comparison {
            operator,
            left,
            right,
        } => {
            let comparison = comparison(*operator);
            let left = static_term(left);
            let right = static_term(right);
            quote! {
                __support::StaticLiteral::Compare {
                    left: #left,
                    comparison: #comparison,
                    right: #right,
                }
            }
        }
    }
}

fn comparison(operator: ComparisonOperator) -> TokenStream {
    match operator {
        ComparisonOperator::Equal => quote!(__support::Comparison::Eq),
        ComparisonOperator::NotEqual => quote!(__support::Comparison::Ne),
        ComparisonOperator::Less => quote!(__support::Comparison::Lt),
        ComparisonOperator::LessEqual => quote!(__support::Comparison::Le),
        ComparisonOperator::Greater => quote!(__support::Comparison::Gt),
        ComparisonOperator::GreaterEqual => quote!(__support::Comparison::Ge),
    }
}

fn static_term(term: &ResolvedTerm) -> TokenStream {
    match term {
        ResolvedTerm::Variable(id) => quote!(__support::StaticTerm::Variable(#id)),
        ResolvedTerm::Wildcard => quote!(__support::StaticTerm::Wildcard),
        ResolvedTerm::Constant(value) => {
            let value = static_value(value);
            quote!(__support::StaticTerm::Constant(#value))
        }
        ResolvedTerm::Aggregate(kind, variable) => {
            let kind = aggregate(*kind);
            quote!(__support::StaticTerm::Aggregate(#kind, #variable))
        }
    }
}

fn aggregate(kind: AggregateKind) -> TokenStream {
    match kind {
        AggregateKind::Count => quote!(__support::Aggregate::Count),
        AggregateKind::Min => quote!(__support::Aggregate::Min),
        AggregateKind::Max => quote!(__support::Aggregate::Max),
        AggregateKind::Sum => quote!(__support::Aggregate::Sum),
    }
}

fn static_value(value: &ConstantValue) -> TokenStream {
    match value {
        ConstantValue::Bool(value) => quote!(__support::StaticValue::Bool(#value)),
        ConstantValue::I64(value) => quote!(__support::StaticValue::I64(#value)),
        ConstantValue::U64(value) => quote!(__support::StaticValue::U64(#value)),
        ConstantValue::Text(value) => quote!(__support::StaticValue::Text(#value)),
        ConstantValue::Bytes(value) => {
            let bytes = value.iter();
            quote!(__support::StaticValue::Bytes(&[#(#bytes),*]))
        }
        ConstantValue::Tuple(values) => {
            let values = values.iter().map(static_value);
            quote!(__support::StaticValue::Tuple(&[#(#values),*]))
        }
        ConstantValue::Newtype { type_name, value } => {
            let value = static_value(value);
            quote! {
                __support::StaticValue::Newtype {
                    type_name: #type_name,
                    value: &#value,
                }
            }
        }
        ConstantValue::Record { type_name, fields } => {
            let fields = fields.iter().map(static_value);
            quote! {
                __support::StaticValue::Record {
                    type_name: #type_name,
                    fields: &[#(#fields),*],
                }
            }
        }
        ConstantValue::Enum { type_name, variant } => quote! {
            __support::StaticValue::Enum {
                type_name: #type_name,
                variant: #variant,
            }
        },
    }
}

fn static_declared_value_type(declaration: &ValidatedType, types: &[ValidatedType]) -> TokenStream {
    let identity = &declaration.identity;
    match &declaration.kind {
        ValidatedTypeKind::Newtype(inner) => {
            let inner = static_value_type(inner, types);
            quote! {
                __support::StaticValueType::Newtype {
                    name: #identity,
                    inner: &#inner,
                }
            }
        }
        ValidatedTypeKind::Enum(variants) => {
            let variants = variants.iter().map(ToString::to_string);
            quote! {
                __support::StaticValueType::Enum {
                    name: #identity,
                    variants: &[#(#variants),*],
                }
            }
        }
        ValidatedTypeKind::Record(fields) => {
            let fields = fields.iter().map(|field| {
                let name = field.name.to_string();
                let value_type = static_value_type(&field.ty, types);
                quote! {
                    __support::StaticTypeField {
                        name: #name,
                        value_type: #value_type,
                    }
                }
            });
            quote! {
                __support::StaticValueType::Record {
                    name: #identity,
                    fields: &[#(#fields),*],
                }
            }
        }
    }
}

fn static_value_type(ty: &ResolvedType, types: &[ValidatedType]) -> TokenStream {
    match ty {
        ResolvedType::Bool => quote!(__support::StaticValueType::Bool),
        ResolvedType::I64 => quote!(__support::StaticValueType::I64),
        ResolvedType::U64 => quote!(__support::StaticValueType::U64),
        ResolvedType::Text => quote!(__support::StaticValueType::Text),
        ResolvedType::Bytes => quote!(__support::StaticValueType::Bytes),
        ResolvedType::Tuple(values) => {
            let values = values.iter().map(|value| static_value_type(value, types));
            quote!(__support::StaticValueType::Tuple(&[#(#values),*]))
        }
        ResolvedType::Named(name) => {
            let declaration = types
                .iter()
                .find(|declaration| declaration.name == name.as_str())
                .expect("validated named state type must resolve during expansion");
            static_declared_value_type(declaration, types)
        }
    }
}

#[derive(Clone, Copy)]
enum TypeScope {
    Program,
    Relation,
}

fn rust_type(ty: &ResolvedType, scope: TypeScope) -> TokenStream {
    match ty {
        ResolvedType::Bool => quote!(bool),
        ResolvedType::I64 => quote!(i64),
        ResolvedType::U64 => quote!(u64),
        ResolvedType::Text => quote!(::std::string::String),
        ResolvedType::Bytes => quote!(::std::vec::Vec<u8>),
        ResolvedType::Tuple(values) => {
            let values = values.iter().map(|value| rust_type(value, scope));
            quote!((#(#values,)*))
        }
        ResolvedType::Named(name) => {
            let name = format_ident!("{name}");
            match scope {
                TypeScope::Program => quote!(#name),
                TypeScope::Relation => quote!(super::#name),
            }
        }
    }
}

fn value_type(ty: &ResolvedType, scope: TypeScope) -> TokenStream {
    match ty {
        ResolvedType::Bool => quote!(__support::ValueType::Bool),
        ResolvedType::I64 => quote!(__support::ValueType::I64),
        ResolvedType::U64 => quote!(__support::ValueType::U64),
        ResolvedType::Text => quote!(__support::ValueType::Text),
        ResolvedType::Bytes => quote!(__support::ValueType::Bytes),
        ResolvedType::Tuple(values) => {
            let values = values.iter().map(|value| value_type(value, scope));
            quote!(__support::ValueType::Tuple(::std::vec![#(#values),*]))
        }
        ResolvedType::Named(_) => {
            let rust_type = rust_type(ty, scope);
            quote!(<#rust_type as __support::StateValue>::value_type())
        }
    }
}

#[cfg(test)]
mod tests {
    use quote::quote;
    use syn::parse2;

    use super::*;

    #[test]
    fn compile_time_program_is_a_static_image_without_runtime_initialization() {
        let authored = parse2(quote! {
            pub mod static_program {
                input relation source(value: u64);
            }
        })
        .expect("parse static program");
        let validated = crate::validate::validate(authored).expect("validate static program");
        let generated = expand(&validated).to_string();

        assert!(
            generated.contains("const IMAGE : & 'static __support :: StaticProgram"),
            "{generated}"
        );
        assert!(!generated.contains("OnceLock"), "{generated}");
        assert!(!generated.contains("ProgramDescriptor"), "{generated}");
    }
}

use syn::{
    Ident, Lit, Result, Token, Type, Visibility, braced, parenthesized,
    parse::{Parse, ParseStream},
    punctuated::Punctuated,
    token,
};

use crate::ast::{
    Atom, AuthoredProgram, ComparisonOperator, Literal, ProgramItem, RelationDeclaration,
    RelationOwnership, Rule, RuleModule, RuleModuleItem, Term, TermKind, TypeDeclaration,
    TypedName,
};

mod keyword {
    syn::custom_keyword!(newtype);
    syn::custom_keyword!(record);
    syn::custom_keyword!(input);
    syn::custom_keyword!(derived);
    syn::custom_keyword!(relation);
    syn::custom_keyword!(rule);
    syn::custom_keyword!(not);
}

impl Parse for AuthoredProgram {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let visibility: Visibility = input.parse()?;
        input.parse::<Token![mod]>()?;
        let name = input.parse()?;
        let content;
        braced!(content in input);
        let mut items = Vec::new();
        while !content.is_empty() {
            items.push(parse_program_item(&content)?);
        }
        if !input.is_empty() {
            return Err(input.error("unexpected tokens after the program module"));
        }
        Ok(Self {
            visibility,
            name,
            items,
        })
    }
}

fn parse_program_item(input: ParseStream<'_>) -> Result<ProgramItem> {
    if input.peek(keyword::newtype) {
        parse_newtype(input).map(ProgramItem::Type)
    } else if input.peek(Token![enum]) {
        parse_enum(input).map(ProgramItem::Type)
    } else if input.peek(keyword::record) {
        parse_record(input).map(ProgramItem::Type)
    } else if input.peek(keyword::input) {
        parse_relation(input, RelationOwnership::Input).map(ProgramItem::Relation)
    } else if input.peek(keyword::derived) {
        parse_relation(input, RelationOwnership::Derived).map(ProgramItem::Relation)
    } else if input.peek(keyword::rule) {
        parse_rule(input).map(ProgramItem::Rule)
    } else if input.peek(Token![mod]) {
        parse_rule_module(input).map(ProgramItem::Module)
    } else {
        Err(input.error(
            "expected newtype, enum, record, input relation, derived relation, rule, or mod",
        ))
    }
}

fn parse_newtype(input: ParseStream<'_>) -> Result<TypeDeclaration> {
    input.parse::<keyword::newtype>()?;
    let name = input.parse()?;
    let content;
    parenthesized!(content in input);
    let inner = content.parse::<Type>()?;
    if !content.is_empty() {
        return Err(content.error("newtype accepts exactly one Rust type"));
    }
    input.parse::<Token![;]>()?;
    Ok(TypeDeclaration::Newtype { name, inner })
}

fn parse_enum(input: ParseStream<'_>) -> Result<TypeDeclaration> {
    input.parse::<Token![enum]>()?;
    let name = input.parse()?;
    let content;
    braced!(content in input);
    let variants = Punctuated::<Ident, Token![,]>::parse_terminated(&content)?
        .into_iter()
        .collect();
    Ok(TypeDeclaration::Enum { name, variants })
}

fn parse_record(input: ParseStream<'_>) -> Result<TypeDeclaration> {
    input.parse::<keyword::record>()?;
    let name = input.parse()?;
    let content;
    braced!(content in input);
    let fields = Punctuated::<TypedName, Token![,]>::parse_terminated(&content)?
        .into_iter()
        .collect();
    Ok(TypeDeclaration::Record { name, fields })
}

impl Parse for TypedName {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        Ok(Self {
            name: input.parse()?,
            ty: {
                input.parse::<Token![:]>()?;
                input.parse()?
            },
        })
    }
}

fn parse_relation(
    input: ParseStream<'_>,
    ownership: RelationOwnership,
) -> Result<RelationDeclaration> {
    match ownership {
        RelationOwnership::Input => {
            input.parse::<keyword::input>()?;
        }
        RelationOwnership::Derived => {
            input.parse::<keyword::derived>()?;
        }
    }
    if input.peek(keyword::relation) {
        input.parse::<keyword::relation>()?;
    }
    let name = input.parse()?;
    let content;
    parenthesized!(content in input);
    let columns = Punctuated::<TypedName, Token![,]>::parse_terminated(&content)?
        .into_iter()
        .collect();
    input.parse::<Token![;]>()?;
    Ok(RelationDeclaration {
        ownership,
        name,
        columns,
    })
}

fn parse_rule_module(input: ParseStream<'_>) -> Result<RuleModule> {
    input.parse::<Token![mod]>()?;
    let name = input.parse()?;
    let content;
    braced!(content in input);
    let mut items = Vec::new();
    while !content.is_empty() {
        if content.peek(keyword::rule) {
            items.push(RuleModuleItem::Rule(parse_rule(&content)?));
        } else if content.peek(Token![mod]) {
            items.push(RuleModuleItem::Module(parse_rule_module(&content)?));
        } else {
            return Err(content.error("rule modules may contain only rule or nested mod items"));
        }
    }
    Ok(RuleModule { name, items })
}

fn parse_rule(input: ParseStream<'_>) -> Result<Rule> {
    input.parse::<keyword::rule>()?;
    let name: Ident = input.parse()?;
    let content;
    braced!(content in input);
    let head = parse_atom(&content)?;
    content.parse::<Token![:]>()?;
    content.parse::<Token![-]>()?;
    let mut body = Vec::new();
    while !content.peek(Token![;]) {
        body.push(parse_literal(&content)?);
        if content.peek(Token![;]) {
            break;
        }
        content.parse::<Token![,]>()?;
    }
    content.parse::<Token![;]>()?;
    if !content.is_empty() {
        return Err(content.error("a rule body must end after its semicolon"));
    }
    if body.is_empty() {
        return Err(syn::Error::new(
            name.span(),
            "a derived rule requires at least one body literal",
        ));
    }
    Ok(Rule { name, head, body })
}

fn parse_literal(input: ParseStream<'_>) -> Result<Literal> {
    if input.peek(keyword::not) {
        let not_token = input.parse::<keyword::not>()?;
        return Ok(Literal::Negative {
            not_span: not_token.span,
            atom: parse_atom(input)?,
        });
    }

    let fork = input.fork();
    let _ = parse_term(&fork)?;
    if comparison_ahead(&fork) {
        let left = parse_term(input)?;
        let operator = parse_comparison(input)?;
        let right = parse_term(input)?;
        Ok(Literal::Comparison {
            left,
            operator,
            right,
        })
    } else {
        parse_atom(input).map(Literal::Positive)
    }
}

fn comparison_ahead(input: ParseStream<'_>) -> bool {
    input.peek(Token![==])
        || input.peek(Token![!=])
        || input.peek(Token![<=])
        || input.peek(Token![>=])
        || input.peek(Token![<])
        || input.peek(Token![>])
}

fn parse_comparison(input: ParseStream<'_>) -> Result<ComparisonOperator> {
    if input.peek(Token![==]) {
        input.parse::<Token![==]>()?;
        Ok(ComparisonOperator::Equal)
    } else if input.peek(Token![!=]) {
        input.parse::<Token![!=]>()?;
        Ok(ComparisonOperator::NotEqual)
    } else if input.peek(Token![<=]) {
        input.parse::<Token![<=]>()?;
        Ok(ComparisonOperator::LessEqual)
    } else if input.peek(Token![>=]) {
        input.parse::<Token![>=]>()?;
        Ok(ComparisonOperator::GreaterEqual)
    } else if input.peek(Token![<]) {
        input.parse::<Token![<]>()?;
        Ok(ComparisonOperator::Less)
    } else if input.peek(Token![>]) {
        input.parse::<Token![>]>()?;
        Ok(ComparisonOperator::Greater)
    } else {
        Err(input.error("expected ==, !=, <, <=, >, or >="))
    }
}

fn parse_atom(input: ParseStream<'_>) -> Result<Atom> {
    let relation = input.parse()?;
    let content;
    parenthesized!(content in input);
    let terms = parse_terms(&content)?;
    Ok(Atom { relation, terms })
}

fn parse_terms(input: ParseStream<'_>) -> Result<Vec<Term>> {
    Punctuated::<TermParser, Token![,]>::parse_terminated(input)
        .map(|terms| terms.into_iter().map(|term| term.0).collect::<Vec<_>>())
}

struct TermParser(Term);

impl Parse for TermParser {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        parse_term(input).map(Self)
    }
}

fn parse_term(input: ParseStream<'_>) -> Result<Term> {
    if input.peek(Token![_]) {
        let token = input.parse::<Token![_]>()?;
        return Ok(Term {
            kind: TermKind::Wildcard,
            span: token.span,
        });
    }
    if input.peek(Token![-]) {
        let minus = input.parse::<Token![-]>()?;
        let literal = input.parse::<syn::LitInt>()?;
        return Ok(Term {
            kind: TermKind::Integer {
                negative: true,
                literal,
            },
            span: minus.span,
        });
    }
    if input.peek(token::Paren) {
        let content;
        let paren = parenthesized!(content in input);
        let terms = Punctuated::<TermParser, Token![,]>::parse_terminated(&content)?;
        let is_group = terms.len() == 1 && !terms.trailing_punct();
        let mut terms = terms.into_iter().map(|term| term.0).collect::<Vec<_>>();
        if is_group {
            return Ok(terms.pop().expect("one grouped term was parsed"));
        }
        return Ok(Term {
            kind: TermKind::Tuple(terms),
            span: paren.span.open(),
        });
    }
    if input.peek(Lit) {
        let literal = input.parse::<Lit>()?;
        let span = literal.span();
        let kind = match literal {
            Lit::Int(literal) => TermKind::Integer {
                negative: false,
                literal,
            },
            Lit::Float(literal) => TermKind::Float(literal),
            Lit::Bool(literal) => TermKind::Boolean(literal.value),
            Lit::Str(literal) => TermKind::Text(literal),
            Lit::ByteStr(literal) => TermKind::Bytes(literal),
            _ => {
                return Err(syn::Error::new(
                    span,
                    "only integer, boolean, string, and byte-string constants are supported",
                ));
            }
        };
        return Ok(Term { kind, span });
    }

    let first = input.parse::<Ident>()?;
    let span = first.span();
    if input.peek(Token![::]) {
        input.parse::<Token![::]>()?;
        let member = input.parse()?;
        return Ok(Term {
            kind: TermKind::Path { ty: first, member },
            span,
        });
    }
    if input.peek(token::Paren) {
        let content;
        parenthesized!(content in input);
        return Ok(Term {
            kind: TermKind::Call {
                function: first,
                arguments: parse_terms(&content)?,
            },
            span,
        });
    }
    if input.peek(token::Brace) {
        let content;
        braced!(content in input);
        let fields = Punctuated::<RecordConstantField, Token![,]>::parse_terminated(&content)?
            .into_iter()
            .map(|field| (field.name, field.value))
            .collect();
        return Ok(Term {
            kind: TermKind::Record { ty: first, fields },
            span,
        });
    }
    Ok(Term {
        kind: TermKind::Variable(first),
        span,
    })
}

struct RecordConstantField {
    name: Ident,
    value: Term,
}

impl Parse for RecordConstantField {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let name = input.parse()?;
        input.parse::<Token![:]>()?;
        let value = parse_term(input)?;
        Ok(Self { name, value })
    }
}

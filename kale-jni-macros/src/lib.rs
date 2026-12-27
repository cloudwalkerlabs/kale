use proc_macro::TokenStream;
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::{Ident, TokenStream as Tokens};
use quote::{format_ident, quote};
use syn::{
    Data, DeriveInput, Error, Fields, GenericParam, Result, Token, braced, parenthesized,
    parse::{Parse, ParseStream},
    parse_macro_input,
};

mod java {
    syn::custom_keyword!(class);
    syn::custom_keyword!(public);
}

struct Class {
    name: String,
    rust_name: Ident,
    members: Vec<Member>,
}

fn qualified_name(input: ParseStream) -> Result<(String, Ident)> {
    let mut last: Ident = input.parse()?;
    let mut name = last.to_string();
    while input.peek(Token![.]) {
        input.parse::<Token![.]>()?;
        last = input.parse()?;
        name.push('.');
        name.push_str(&last.to_string());
    }
    Ok((name, last))
}

fn alias(input: ParseStream, default: Ident) -> Result<Ident> {
    if input.peek(Token![as]) {
        input.parse::<Token![as]>()?;
        input.parse()
    } else {
        Ok(default)
    }
}

impl Parse for Class {
    fn parse(input: ParseStream) -> Result<Self> {
        input.parse::<java::class>()?;
        let (name, last) = qualified_name(input)?;
        let rust_name = alias(input, last)?;
        let body;
        braced!(body in input);
        let mut members = Vec::new();
        while !body.is_empty() {
            members.push(body.parse()?);
        }
        Ok(Self {
            name,
            rust_name,
            members,
        })
    }
}

enum Kind {
    Method(Vec<(Type, Ident)>),
    Field { writable: bool },
}

struct Member {
    name: Ident,
    rust_name: Ident,
    is_static: bool,
    ty: Type,
    kind: Kind,
}

impl Parse for Member {
    fn parse(input: ParseStream) -> Result<Self> {
        input.parse::<java::public>()?;
        let is_static = input.parse::<Option<Token![static]>>()?.is_some();
        let is_final = input.parse::<Option<Token![final]>>()?.is_some();
        let ty: Type = input.parse()?;
        let name: Ident = input.parse()?;
        let kind = if input.peek(syn::token::Paren) {
            let args;
            parenthesized!(args in input);
            let mut parameters = Vec::new();
            while !args.is_empty() {
                let ty: Type = args.parse()?;
                let arg: Ident = args.parse()?;
                if matches!(ty, Type::Void) {
                    return Err(Error::new(arg.span(), "a parameter cannot be void"));
                }
                parameters.push((ty, arg));
                if !args.is_empty() {
                    args.parse::<Token![,]>()?;
                }
            }
            Kind::Method(parameters)
        } else {
            if matches!(ty, Type::Void) {
                return Err(Error::new(name.span(), "a field cannot be void"));
            }
            Kind::Field {
                writable: !is_final,
            }
        };
        let rust_name = alias(input, name.clone())?;
        input.parse::<Token![;]>()?;
        Ok(Self {
            name,
            rust_name,
            is_static,
            ty,
            kind,
        })
    }
}

enum Type {
    Void,
    Primitive(&'static str, Tokens),
    String,
    Object(String),
}

impl Parse for Type {
    fn parse(input: ParseStream) -> Result<Self> {
        let (name, last) = qualified_name(input)?;
        Ok(match name.as_str() {
            "void" => Self::Void,
            "boolean" => Self::Primitive("Z", quote!(bool)),
            "byte" => Self::Primitive("B", quote!(i8)),
            "char" => Self::Primitive("C", quote!(u16)),
            "short" => Self::Primitive("S", quote!(i16)),
            "int" => Self::Primitive("I", quote!(i32)),
            "long" => Self::Primitive("J", quote!(i64)),
            "float" => Self::Primitive("F", quote!(f32)),
            "double" => Self::Primitive("D", quote!(f64)),
            "String" | "java.lang.String" => Self::String,
            _ if name.contains('.') => Self::Object(name),
            _ => return Err(Error::new(last.span(), "use a fully qualified Java type")),
        })
    }
}

impl Type {
    fn descriptor(&self) -> String {
        match self {
            Self::Void => "V".into(),
            Self::Primitive(code, _) => (*code).into(),
            Self::String => "Ljava/lang/String;".into(),
            Self::Object(name) => format!("L{};", name.replace('.', "/")),
        }
    }

    fn parameter(&self) -> Tokens {
        match self {
            Self::Void => unreachable!(),
            Self::Primitive(_, ty) => ty.clone(),
            Self::String => quote!(&jni::objects::JString<'_>),
            Self::Object(_) => quote!(&jni::objects::JObject<'_>),
        }
    }

    fn marker(&self) -> Tokens {
        match self {
            Self::Void => quote!(()),
            Self::Primitive(_, ty) => ty.clone(),
            Self::String => quote!(jni::objects::JString<'static>),
            Self::Object(_) => quote!(jni::objects::JObject<'static>),
        }
    }

    fn field_type(&self) -> Tokens {
        match self {
            Self::String => quote!(&'a jni::objects::JString<'a>),
            Self::Object(_) => quote!(&'a jni::objects::JObject<'a>),
            _ => self.parameter(),
        }
    }
}

impl Member {
    fn generate(&self, class: &Ident, index: usize) -> (Tokens, Tokens, Option<Ident>) {
        let descriptor = format_ident!("DESCRIPTOR_{index}");
        let name = self.name.to_string();
        let rust_name = &self.rust_name;
        let result = self.ty.marker();
        let target = if self.is_static {
            quote!(&self.binding)
        } else {
            quote!(&self.receiver)
        };
        let (descriptor_type, signature, structs, accessors, exported) = match &self.kind {
            Kind::Method(args) => {
                let descriptor_type = if self.is_static {
                    quote!(runtime::JavaStaticMethodDescriptor)
                } else {
                    quote!(runtime::JavaMethodDescriptor)
                };
                let parameters: String = args.iter().map(|(ty, _)| ty.descriptor()).collect();
                let signature = format!("({parameters}){}", self.ty.descriptor());
                let params = args.iter().map(|(ty, name)| {
                    let ty = ty.parameter();
                    quote!(#name: #ty)
                });
                let mut structs = Tokens::new();
                let mut named = Tokens::new();
                let mut exported = None;
                let (input, values) = if args.is_empty() {
                    (quote!(()), quote!(()))
                } else {
                    let mut method = rust_name.to_string();
                    if let Some(first) = method.get_mut(..1) {
                        first.make_ascii_uppercase();
                    }
                    let args_name = format_ident!("{class}{method}Args");
                    let named_method = format_ident!("{rust_name}_named");
                    let borrowed = args
                        .iter()
                        .any(|(ty, _)| matches!(ty, Type::String | Type::Object(_)));
                    let lifetime = borrowed.then(|| quote!(<'a>));
                    let static_lifetime = borrowed.then(|| quote!(<'static>));
                    let input_lifetime = borrowed.then(|| quote!(<'_>));
                    let fields = args.iter().map(|(ty, name)| {
                        let ty = ty.field_type();
                        quote!(pub #name: #ty)
                    });
                    let names = args.iter().map(|(_, name)| name);
                    structs = quote! {
                        #[derive(runtime::JniArgs)]
                        pub struct #args_name #lifetime {
                            #(#fields,)*
                        }
                    };
                    named = quote! {
                        #[allow(non_snake_case)]
                        pub fn #named_method<'local>(&self, env: &mut jni::Env<'local>, args: #args_name #input_lifetime)
                            -> jni::errors::Result<<#result as runtime::JniReturn>::Output<'local>>
                        {
                            #descriptor.call(env, #target, args)
                        }
                    };
                    exported = Some(args_name.clone());
                    (
                        quote!(#args_name #static_lifetime),
                        quote!(#args_name { #(#names,)* }),
                    )
                };
                let accessors = quote! {
                    #[allow(non_snake_case)]
                    pub fn #rust_name<'local>(&self, __env: &mut jni::Env<'local>, #(#params),*)
                        -> jni::errors::Result<<#result as runtime::JniReturn>::Output<'local>>
                    {
                        #descriptor.call(__env, #target, #values)
                    }
                    #named
                };
                (
                    quote!(#descriptor_type<#input, #result>),
                    signature,
                    structs,
                    accessors,
                    exported,
                )
            }
            Kind::Field { writable } => {
                let descriptor_type = if self.is_static {
                    quote!(runtime::JavaStaticFieldDescriptor)
                } else {
                    quote!(runtime::JavaFieldDescriptor)
                };
                let getter = format_ident!("get_{rust_name}");
                let setter = format_ident!("set_{rust_name}");
                let ty = self.ty.parameter();
                let write = writable.then(|| quote! {
                    #[allow(non_snake_case)]
                    pub fn #setter(&self, env: &mut jni::Env<'_>, value: #ty) -> jni::errors::Result<()> {
                        #descriptor.set(env, #target, value)
                    }
                });
                let accessors = quote! {
                    #[allow(non_snake_case)]
                    pub fn #getter<'local>(&self, env: &mut jni::Env<'local>)
                        -> jni::errors::Result<<#result as runtime::JniReturn>::Output<'local>>
                    {
                        #descriptor.get(env, #target)
                    }
                    #write
                };
                (
                    quote!(#descriptor_type<#result>),
                    self.ty.descriptor(),
                    Tokens::new(),
                    accessors,
                    None,
                )
            }
        };
        let declaration = quote! {
            #structs
            static #descriptor: #descriptor_type = <#descriptor_type>::new(
                #index, jni::jni_str!(jni = jni, #name), jni::jni_sig!(jni = jni, #signature)
            );
        };
        (declaration, accessors, exported)
    }
}

fn runtime_path() -> Result<Tokens> {
    match crate_name("kale-jni") {
        Ok(FoundCrate::Itself) => Ok(quote!(::kale_jni)),
        Ok(FoundCrate::Name(name)) => {
            let ident = format_ident!("{name}");
            Ok(quote!(::#ident))
        }
        Err(error) => Err(Error::new(proc_macro2::Span::call_site(), error)),
    }
}

impl Class {
    fn generate(&self) -> Result<Tokens> {
        let runtime = runtime_path()?;
        let class = &self.rust_name;
        let receiver = format_ident!("{class}Ref");
        let module = format_ident!("__kale_jni_{class}");
        let name = &self.name;
        let mut declarations = Vec::new();
        let count = self.members.len();
        let mut exports = Vec::new();
        let mut statics = Vec::new();
        let mut instances = Vec::new();
        for (index, member) in self.members.iter().enumerate() {
            let (declaration, accessors, exported) = member.generate(class, index);
            declarations.push(declaration);
            exports.extend(exported);
            if member.is_static {
                statics.push(accessors);
            } else {
                instances.push(accessors);
            }
        }
        Ok(quote! {
            #[allow(non_snake_case)]
            mod #module {
                use #runtime as runtime;
                use runtime::jni;

                #(#declarations)*

                pub struct #class {
                    binding: runtime::ClassBinding<#count>,
                }

                impl #class {
                    pub fn load(env: &mut jni::Env<'_>, loader: &jni::refs::LoaderContext<'_, '_>)
                        -> jni::errors::Result<Self>
                    {
                        let binding = runtime::ClassBinding::load(env, loader, jni::jni_str!(jni = jni, #name))?;
                        Ok(Self { binding })
                    }

                    pub fn bind<'a>(&'a self, env: &mut jni::Env<'_>, object: &'a jni::objects::JObject<'a>)
                        -> jni::errors::Result<#receiver<'a>>
                    {
                        Ok(#receiver { receiver: self.binding.bind(env, object)? })
                    }

                    #(#statics)*
                }

                pub struct #receiver<'a> {
                    receiver: runtime::Receiver<'a, #count>,
                }

                impl #receiver<'_> {
                    #(#instances)*
                }
            }

            pub use #module::{#class, #receiver, #(#exports,)*};
        })
    }
}

/// Declare a Java class and generate a reusable weak binding and a typed
/// receiver. See the `kale-jni` crate documentation for the declaration syntax.
#[proc_macro]
pub fn declare_java_access(input: TokenStream) -> TokenStream {
    parse_macro_input!(input as Class)
        .generate()
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

/// Convert a named struct into JNI arguments. Use `#[jni(index = N)]` to
/// reserve a zero-based position and `#[jni(ignore)]` to omit a field.
/// Remaining fields fill free positions in declaration order.
#[proc_macro_derive(JniArgs, attributes(jni))]
pub fn derive_jni_args(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    generate_args(&input)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn generate_args(input: &DeriveInput) -> Result<Tokens> {
    let runtime = runtime_path()?;
    let name = &input.ident;
    let Data::Struct(data) = &input.data else {
        return Err(Error::new_spanned(name, "JniArgs requires a named struct"));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(Error::new_spanned(name, "JniArgs requires named fields"));
    };
    let generics = &input.generics;
    let (marker, borrowed) = match generics.params.len() {
        0 => (quote!(#name), quote!(#name)),
        1 if matches!(generics.params.first(), Some(GenericParam::Lifetime(_))) => {
            (quote!(#name<'static>), quote!(#name<'a>))
        }
        _ => {
            return Err(Error::new_spanned(
                generics,
                "JniArgs supports at most one lifetime and no type parameters",
            ));
        }
    };
    let names = argument_fields(fields)?;
    let count = names.len();
    Ok(quote! {
        impl #runtime::JniArgs<#count> for #marker {
            type Input<'a> = #borrowed;
            fn into_values<'a>(args: Self::Input<'a>) -> [#runtime::jni::JValue<'a>; #count] {
                [#(#runtime::jni::JValue::from(args.#names)),*]
            }
        }
    })
}

fn argument_fields(fields: &syn::FieldsNamed) -> Result<Vec<&Ident>> {
    let mut indexed = Vec::new();
    let mut unassigned = Vec::new();
    for field in &fields.named {
        let name = field.ident.as_ref().expect("named field");
        let mut index = None;
        let mut ignore = false;
        for attr in field
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("jni"))
        {
            if attr.meta.require_list()?.tokens.is_empty() {
                return Err(Error::new_spanned(attr, "expected `index = N` or `ignore`"));
            }
            attr.parse_nested_meta(|meta| {
                if index.is_some() || ignore {
                    return Err(meta.error("use only one JNI option per field"));
                }
                if meta.path.is_ident("ignore") {
                    ignore = true;
                } else if meta.path.is_ident("index") {
                    index = Some(meta.value()?.parse::<syn::LitInt>()?);
                } else {
                    return Err(meta.error("expected `index = N` or `ignore`"));
                }
                Ok(())
            })?;
        }
        if let Some(index) = index {
            indexed.push((index, name));
        } else if !ignore {
            unassigned.push(name);
        }
    }

    let count = indexed.len() + unassigned.len();
    let mut slots = vec![None; count];
    for (literal, name) in indexed {
        let index = literal.base10_parse::<usize>()?;
        let slot = slots.get_mut(index).ok_or_else(|| {
            Error::new_spanned(
                &literal,
                format!("JNI argument index must be in 0..{count}"),
            )
        })?;
        if slot.replace(name).is_some() {
            return Err(Error::new_spanned(
                &literal,
                format!("duplicate JNI argument index {index}"),
            ));
        }
    }
    let mut remaining = unassigned.into_iter();
    Ok(slots
        .into_iter()
        .map(|slot| {
            slot.unwrap_or_else(|| remaining.next().expect("one field per unassigned slot"))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_argument_positions() {
        for (input, message) in [
            (
                quote!(
                    struct Args {
                        #[jni(index = 0)]
                        a: i32,
                        #[jni(index = 0)]
                        b: i32,
                    }
                ),
                "duplicate JNI argument index 0",
            ),
            (
                quote!(
                    struct Args {
                        #[jni(index = 1)]
                        a: i32,
                        #[jni(ignore)]
                        b: i32,
                    }
                ),
                "JNI argument index must be in 0..1",
            ),
            (
                quote!(
                    struct Args {
                        #[jni(ignore, index = 0)]
                        a: i32,
                    }
                ),
                "use only one JNI option per field",
            ),
            (
                quote!(
                    struct Args {
                        #[jni(index = 0)]
                        #[jni(index = 1)]
                        a: i32,
                    }
                ),
                "use only one JNI option per field",
            ),
            (
                quote!(
                    struct Args {
                        #[jni(skip)]
                        a: i32,
                    }
                ),
                "expected `index = N` or `ignore`",
            ),
            (
                quote!(
                    struct Args {
                        #[jni()]
                        a: i32,
                    }
                ),
                "expected `index = N` or `ignore`",
            ),
        ] {
            let input: DeriveInput = syn::parse2(input).unwrap();
            let Data::Struct(data) = input.data else {
                unreachable!()
            };
            let Fields::Named(fields) = data.fields else {
                unreachable!()
            };
            assert_eq!(argument_fields(&fields).unwrap_err().to_string(), message);
        }
    }
}

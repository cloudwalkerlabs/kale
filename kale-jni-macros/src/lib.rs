use proc_macro::TokenStream;
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::{Ident, TokenStream as Tokens};
use quote::{format_ident, quote};
use syn::{
    Data, DeriveInput, Error, Fields, GenericParam, Result, Token, braced, bracketed,
    ext::IdentExt,
    parenthesized,
    parse::{Parse, ParseStream},
    parse_macro_input,
};

mod java {
    syn::custom_keyword!(class);
    syn::custom_keyword!(public);
    syn::custom_keyword!(new);
}

struct Class {
    name: String,
    rust_name: Ident,
    members: Vec<Member>,
}

fn qualified_name(input: ParseStream) -> Result<(String, Ident)> {
    let mut last = input.call(Ident::parse_any)?;
    let mut name = last.unraw().to_string();
    let mut rust_default = last.clone();
    while input.peek(Token![.]) || input.peek(Token![$]) {
        if input.peek(Token![.]) {
            input.parse::<Token![.]>()?;
            last = input.call(Ident::parse_any)?;
            name.push('.');
            name.push_str(&last.unraw().to_string());
            rust_default = last.clone();
        } else {
            input.parse::<Token![$]>()?;
            last = input.call(Ident::parse_any)?;
            let segment = last.unraw().to_string();
            name.push('$');
            name.push_str(&segment);
            rust_default = format_ident!("{}{}", rust_default.unraw(), segment, span = last.span());
        }
    }
    Ok((name, rust_default))
}

fn require_rust_ident(ident: Ident) -> Result<Ident> {
    if syn::parse_str::<Ident>(&ident.to_string()).is_ok() {
        Ok(ident)
    } else {
        let name = ident.unraw();
        Err(Error::new(
            ident.span(),
            format!("Java name `{name}` is a Rust keyword; use `as <name>`"),
        ))
    }
}

fn alias(input: ParseStream, default: Ident, require_ident: bool) -> Result<Ident> {
    if input.peek(Token![as]) {
        input.parse::<Token![as]>()?;
        input.parse()
    } else if require_ident {
        require_rust_ident(default)
    } else {
        Ok(default)
    }
}

impl Parse for Class {
    fn parse(input: ParseStream) -> Result<Self> {
        input.parse::<java::class>()?;
        let (name, last) = qualified_name(input)?;
        let rust_name = alias(input, last, true)?;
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
    Constructor(Vec<(Type, Ident)>),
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
        let mut is_static = false;
        let mut is_final = false;
        loop {
            if input.peek(Token![static]) {
                let token = input.parse::<Token![static]>()?;
                if is_static {
                    return Err(Error::new(token.span, "duplicate `static` modifier"));
                }
                is_static = true;
            } else if input.peek(Token![final]) {
                let token = input.parse::<Token![final]>()?;
                if is_final {
                    return Err(Error::new(token.span, "duplicate `final` modifier"));
                }
                is_final = true;
            } else {
                break;
            }
        }
        if input.peek(java::new) && input.peek2(syn::token::Paren) {
            let new_kw = input.parse::<java::new>()?;
            if is_static || is_final {
                return Err(Error::new(
                    new_kw.span,
                    "constructors cannot be `static` or `final`",
                ));
            }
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
            let default_ident = Ident::new("new", new_kw.span);
            let rust_name = alias(input, default_ident.clone(), true)?;
            input.parse::<Token![;]>()?;
            return Ok(Self {
                name: default_ident,
                rust_name,
                is_static: true,
                ty: Type::Void,
                kind: Kind::Constructor(parameters),
            });
        }
        let ty: Type = input.parse()?;
        let name = input.call(Ident::parse_any)?;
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
        let rust_name = alias(input, name.clone(), matches!(kind, Kind::Method(_)))?;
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
    Array(Box<Type>),
}

impl Parse for Type {
    fn parse(input: ParseStream) -> Result<Self> {
        let (name, last) = qualified_name(input)?;
        let mut ty = match name.as_str() {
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
        };
        while input.peek(syn::token::Bracket) {
            if matches!(ty, Self::Void) {
                return Err(Error::new(last.span(), "cannot form an array of void"));
            }
            let inner;
            bracketed!(inner in input);
            if !inner.is_empty() {
                return Err(inner.error("array brackets must be empty"));
            }
            ty = Self::Array(Box::new(ty));
        }
        Ok(ty)
    }
}

impl Type {
    fn descriptor(&self) -> String {
        match self {
            Self::Void => "V".into(),
            Self::Primitive(code, _) => (*code).into(),
            Self::String => "Ljava/lang/String;".into(),
            Self::Object(name) => format!("L{};", name.replace('.', "/")),
            Self::Array(inner) => format!("[{}", inner.descriptor()),
        }
    }

    fn parameter(&self) -> Tokens {
        match self {
            Self::Void => unreachable!(),
            Self::Primitive(_, ty) => ty.clone(),
            Self::String => quote!(&jni::objects::JString<'_>),
            Self::Object(_) | Self::Array(_) => quote!(&jni::objects::JObject<'_>),
        }
    }

    fn marker(&self) -> Tokens {
        match self {
            Self::Void => quote!(()),
            Self::Primitive(_, ty) => ty.clone(),
            Self::String => quote!(jni::objects::JString<'static>),
            Self::Object(_) | Self::Array(_) => quote!(jni::objects::JObject<'static>),
        }
    }

    fn field_type(&self) -> Tokens {
        match self {
            Self::String => quote!(&'a jni::objects::JString<'a>),
            Self::Object(_) | Self::Array(_) => quote!(&'a jni::objects::JObject<'a>),
            _ => self.parameter(),
        }
    }
}

impl Member {
    fn generate(&self, class: &Ident, index: usize) -> (Tokens, Tokens, Option<Ident>) {
        let descriptor = format_ident!("DESCRIPTOR_{index}");
        let name = self.name.unraw().to_string();
        let rust_name = &self.rust_name;
        let rust_stem = rust_name.unraw();
        let class_stem = class.unraw();
        let result = self.ty.marker();
        let target = if self.is_static {
            quote!(&self.binding)
        } else {
            quote!(&self.receiver)
        };
        let (descriptor_decl, accessors, exported) = match &self.kind {
            Kind::Constructor(args) => {
                let parameters: String = args.iter().map(|(ty, _)| ty.descriptor()).collect();
                let signature = format!("({parameters})V");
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
                    let mut method = rust_stem.to_string();
                    if let Some(first) = method.get_mut(..1) {
                        first.make_ascii_uppercase();
                    }
                    let args_name = format_ident!("{class_stem}{method}Args");
                    let named_method = format_ident!("{rust_stem}_named");
                    let borrowed = args.iter().any(|(ty, _)| {
                        matches!(ty, Type::String | Type::Object(_) | Type::Array(_))
                    });
                    let lifetime = borrowed.then(|| quote!(<'a>));
                    let static_lifetime = borrowed.then(|| quote!(<'static>));
                    let input_lifetime = borrowed.then(|| quote!(<'_>));
                    let fields = args.iter().map(|(ty, name)| {
                        let ty = ty.field_type();
                        quote!(pub #name: #ty)
                    });
                    let names = args.iter().map(|(_, name)| name);
                    structs = quote! {
                        #[derive(Debug, Clone, Copy, runtime::JniArgs)]
                        pub struct #args_name #lifetime {
                            #(#fields,)*
                        }
                    };
                    named = quote! {
                        #[allow(non_snake_case)]
                        pub fn #named_method<'local>(&self, env: &mut jni::Env<'local>, args: #args_name #input_lifetime)
                            -> jni::errors::Result<jni::objects::JObject<'local>>
                        {
                            #descriptor.call(env, &self.binding, args)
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
                    pub fn #rust_name<'local>(&self, __kale_jni_env: &mut jni::Env<'local>, #(#params),*)
                        -> jni::errors::Result<jni::objects::JObject<'local>>
                    {
                        #descriptor.call(__kale_jni_env, &self.binding, #values)
                    }
                    #named
                };
                let declaration = quote! {
                    #structs
                    static #descriptor: runtime::JavaConstructorDescriptor<#input> =
                        runtime::JavaConstructorDescriptor::new(
                            #index, jni::jni_sig!(jni = jni, #signature)
                        );
                };
                (declaration, accessors, exported)
            }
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
                    let mut method = rust_stem.to_string();
                    if let Some(first) = method.get_mut(..1) {
                        first.make_ascii_uppercase();
                    }
                    let args_name = format_ident!("{class_stem}{method}Args");
                    let named_method = format_ident!("{rust_stem}_named");
                    let borrowed = args.iter().any(|(ty, _)| {
                        matches!(ty, Type::String | Type::Object(_) | Type::Array(_))
                    });
                    let lifetime = borrowed.then(|| quote!(<'a>));
                    let static_lifetime = borrowed.then(|| quote!(<'static>));
                    let input_lifetime = borrowed.then(|| quote!(<'_>));
                    let fields = args.iter().map(|(ty, name)| {
                        let ty = ty.field_type();
                        quote!(pub #name: #ty)
                    });
                    let names = args.iter().map(|(_, name)| name);
                    structs = quote! {
                        #[derive(Debug, Clone, Copy, runtime::JniArgs)]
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
                    pub fn #rust_name<'local>(&self, __kale_jni_env: &mut jni::Env<'local>, #(#params),*)
                        -> jni::errors::Result<<#result as runtime::JniReturn>::Output<'local>>
                    {
                        #descriptor.call(__kale_jni_env, #target, #values)
                    }
                    #named
                };
                let declaration = quote! {
                    #structs
                    static #descriptor: #descriptor_type<#input, #result> =
                        <#descriptor_type<#input, #result>>::new(
                            #index, jni::jni_str!(jni = jni, #name), jni::jni_sig!(jni = jni, #signature)
                        );
                };
                (declaration, accessors, exported)
            }
            Kind::Field { writable } => {
                let descriptor_type = if self.is_static {
                    quote!(runtime::JavaStaticFieldDescriptor)
                } else {
                    quote!(runtime::JavaFieldDescriptor)
                };
                let getter = format_ident!("get_{rust_stem}");
                let setter = format_ident!("set_{rust_stem}");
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
                let signature = self.ty.descriptor();
                let declaration = quote! {
                    static #descriptor: #descriptor_type<#result> =
                        <#descriptor_type<#result>>::new(
                            #index, jni::jni_str!(jni = jni, #name), jni::jni_sig!(jni = jni, #signature)
                        );
                };
                (declaration, accessors, None)
            }
        };
        (descriptor_decl, accessors, exported)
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
        let class_stem = class.unraw();
        let receiver = format_ident!("{class_stem}Ref");
        let module = format_ident!("__kale_jni_{class_stem}");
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
            #[allow(non_snake_case, dead_code, clippy::too_many_arguments)]
            mod #module {
                use #runtime as runtime;
                use runtime::jni;

                #(#declarations)*

                pub struct #class {
                    binding: runtime::ClassBinding<#count>,
                }

                impl #class {
                    pub const CLASS_NAME: &'static jni::strings::JNIStr =
                        jni::jni_str!(jni = jni, #name);

                    pub fn from_class(env: &mut jni::Env<'_>, class: &jni::objects::JClass<'_>)
                        -> jni::errors::Result<Self>
                    {
                        let binding = runtime::ClassBinding::from_class(env, class)?;
                        Ok(Self { binding })
                    }

                    pub fn load(env: &mut jni::Env<'_>, loader: &jni::refs::LoaderContext<'_, '_>)
                        -> jni::errors::Result<Self>
                    {
                        let binding = runtime::ClassBinding::load(env, loader, Self::CLASS_NAME)?;
                        Ok(Self { binding })
                    }

                    pub fn class<'local>(&self, env: &mut jni::Env<'local>)
                        -> jni::errors::Result<jni::refs::Auto<'local, jni::objects::JClass<'local>>>
                    {
                        self.binding.class(env)
                    }

                    pub fn is_instance_of(&self, env: &mut jni::Env<'_>, object: &jni::objects::JObject<'_>)
                        -> jni::errors::Result<bool>
                    {
                        self.binding.is_instance_of(env, object)
                    }

                    pub fn bind<'a>(&'a self, env: &mut jni::Env<'_>, object: &'a jni::objects::JObject<'a>)
                        -> jni::errors::Result<#receiver<'a>>
                    {
                        Ok(#receiver { receiver: self.binding.bind(env, object)? })
                    }

                    #(#statics)*
                }

                impl runtime::JavaBinding for #class {
                    const CLASS_NAME: &'static jni::strings::JNIStr = Self::CLASS_NAME;

                    fn from_class(env: &mut jni::Env<'_>, class: &jni::objects::JClass<'_>)
                        -> jni::errors::Result<Self>
                    {
                        Self::from_class(env, class)
                    }

                    fn class<'local>(&self, env: &mut jni::Env<'local>)
                        -> jni::errors::Result<jni::refs::Auto<'local, jni::objects::JClass<'local>>>
                    {
                        Self::class(self, env)
                    }
                }

                #[derive(Clone, Copy)]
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
    let name = &input.ident;
    let Data::Struct(data) = &input.data else {
        return Err(Error::new_spanned(name, "JniArgs requires a named struct"));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(Error::new_spanned(name, "JniArgs requires named fields"));
    };
    let generics = &input.generics;
    if let Some(where_clause) = &generics.where_clause {
        return Err(Error::new_spanned(
            where_clause,
            "JniArgs does not support where clauses",
        ));
    }
    let (marker, borrowed) = match generics.params.len() {
        0 => (quote!(#name), quote!(#name)),
        1 => match generics.params.first() {
            Some(GenericParam::Lifetime(lifetime)) if lifetime.bounds.is_empty() => {
                (quote!(#name<'static>), quote!(#name<'a>))
            }
            _ => {
                return Err(Error::new_spanned(
                    generics,
                    "JniArgs supports at most one unbounded lifetime and no type parameters",
                ));
            }
        },
        _ => {
            return Err(Error::new_spanned(
                generics,
                "JniArgs supports at most one unbounded lifetime and no type parameters",
            ));
        }
    };
    let names = argument_fields(fields)?;
    let runtime = runtime_path()?;
    let count = names.len();
    let arg_ident = if names.is_empty() {
        quote!(_args)
    } else {
        quote!(args)
    };
    Ok(quote! {
        #[automatically_derived]
        impl #runtime::JniArgs<#count> for #marker {
            type Input<'a> = #borrowed;
            fn into_values<'a>(#arg_ident: Self::Input<'a>) -> [#runtime::jni::JValue<'a>; #count] {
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

    #[test]
    fn parses_keywords_raw_idents_and_modifier_order() {
        let class: Class = syn::parse2(quote! {
            class java.lang.ref.WeakReference {
                public final static String TAG;
                public int type;
                public int r#match(int r#type);
                public java.lang.r#ref.WeakReference match(java.lang.ref.WeakReference other) as java_match;
            }
        })
        .unwrap();
        assert_eq!(class.name, "java.lang.ref.WeakReference");
        assert_eq!(class.rust_name, "WeakReference");
        assert_eq!(class.members.len(), 4);
        assert!(class.members[0].is_static);
        assert!(matches!(
            class.members[0].kind,
            Kind::Field { writable: false }
        ));
        assert_eq!(class.members[1].name.unraw().to_string(), "type");
        assert_eq!(class.members[2].name.unraw().to_string(), "match");
        assert_eq!(
            class.members[3].ty.descriptor(),
            "Ljava/lang/ref/WeakReference;"
        );

        let (decl, accessors, exported) = class.members[2].generate(&class.rust_name, 2);
        let decl_str = decl.to_string();
        assert!(decl_str.contains("\"match\""));
        assert!(!decl_str.contains("r#match"));
        assert!(decl_str.contains("WeakReferenceMatchArgs"));
        assert_eq!(exported.unwrap().to_string(), "WeakReferenceMatchArgs");
        assert!(accessors.to_string().contains("match_named"));
    }

    #[test]
    fn parses_nested_classes_arrays_and_constructors() {
        let class: Class = syn::parse2(quote! {
            class androidx.recyclerview.widget.RecyclerView$Adapter {
                public new();
                public new(int capacity) as with_capacity;
                public void apply(int[] values, int[][] matrix, String[] names, com.example.Outer$Inner[] items);
            }
        })
        .unwrap();
        assert_eq!(
            class.name,
            "androidx.recyclerview.widget.RecyclerView$Adapter"
        );
        assert_eq!(class.rust_name, "RecyclerViewAdapter");
        assert_eq!(class.members.len(), 3);

        let (ctor0_decl, _, _) = class.members[0].generate(&class.rust_name, 0);
        assert!(ctor0_decl.to_string().contains("\"()V\""));

        let (ctor1_decl, ctor1_acc, ctor1_exp) = class.members[1].generate(&class.rust_name, 1);
        assert!(ctor1_decl.to_string().contains("\"(I)V\""));
        assert_eq!(
            ctor1_exp.unwrap().to_string(),
            "RecyclerViewAdapterWith_capacityArgs"
        );
        assert!(ctor1_acc.to_string().contains("with_capacity_named"));

        let (arr_decl, _, _) = class.members[2].generate(&class.rust_name, 2);
        assert!(
            arr_decl
                .to_string()
                .contains("\"([I[[I[Ljava/lang/String;[Lcom/example/Outer$Inner;)V\"")
        );
    }

    #[test]
    fn rejects_invalid_class_declarations_and_derive_generics() {
        for (input, message) in [
            (
                quote!(
                    class com.example.mod {}
                ),
                "Java name `mod` is a Rust keyword; use `as <name>`",
            ),
            (
                quote!(
                    class com.example.Foo {
                        public void match();
                    }
                ),
                "Java name `match` is a Rust keyword; use `as <name>`",
            ),
            (
                quote!(
                    class com.example.Foo {
                        public static static int x;
                    }
                ),
                "duplicate `static` modifier",
            ),
            (
                quote!(
                    class com.example.Foo {
                        public final final int x;
                    }
                ),
                "duplicate `final` modifier",
            ),
            (
                quote!(
                    class com.example.Foo {
                        public static new();
                    }
                ),
                "constructors cannot be `static` or `final`",
            ),
            (
                quote!(
                    class com.example.Foo {
                        public void[] bad();
                    }
                ),
                "cannot form an array of void",
            ),
            (
                quote!(
                    class com.example.Foo {
                        public int[3] bad();
                    }
                ),
                "array brackets must be empty",
            ),
        ] {
            assert_eq!(
                syn::parse2::<Class>(input)
                    .err()
                    .expect("expected parse error")
                    .to_string(),
                message
            );
        }

        for (input, message) in [
            (
                quote!(
                    struct Args<'a: 'static> {
                        x: &'a i32,
                    }
                ),
                "JniArgs supports at most one unbounded lifetime and no type parameters",
            ),
            (
                quote!(
                    struct Args<'a>
                    where
                        'a: 'static,
                    {
                        x: &'a i32,
                    }
                ),
                "JniArgs does not support where clauses",
            ),
        ] {
            let input: DeriveInput = syn::parse2(input).unwrap();
            assert_eq!(generate_args(&input).unwrap_err().to_string(), message);
        }
    }
}

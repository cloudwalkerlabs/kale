use proc_macro::TokenStream;
use proc_macro_crate::{FoundCrate, crate_name};
use proc_macro2::{Ident, TokenStream as Tokens};
use quote::{format_ident, quote};
use syn::{
    Error, Result, Token, braced, parenthesized,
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
                let mut arg: Ident = args.parse()?;
                if matches!(arg.to_string().as_str(), "env" | "class" | "member" | "id") {
                    arg = format_ident!("java_{arg}");
                }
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

    fn argument(&self, name: &Ident) -> Tokens {
        match self {
            Self::Primitive("Z", _) => quote!(jni::JValue::Bool(#name)),
            _ => quote!(jni::JValue::from(#name)),
        }
    }

    fn check(&self, arg: &Ident, index: usize) -> Tokens {
        match self {
            Self::Object(name) => quote! {
                member.check_argument(env, &*class, #index, #arg, jni::jni_str!(jni = jni, #name))?;
            },
            _ => Tokens::new(),
        }
    }

    fn output(&self) -> (Tokens, Tokens) {
        match self {
            Self::Void => (quote!(()), quote!(value.v())),
            Self::Primitive("Z", ty) => (ty.clone(), quote!(value.z())),
            Self::Primitive(_, ty) => (ty.clone(), quote!(value.try_into())),
            Self::String => (
                quote!(Option<jni::objects::JString<'local>>),
                quote! {
                    let object = value.l()?;
                    if object.is_null() {
                        Ok(None)
                    } else {
                        env.cast_local::<jni::objects::JString>(object).map(Some)
                    }
                },
            ),
            Self::Object(_) => (
                quote!(Option<jni::objects::JObject<'local>>),
                quote! {
                    let object = value.l()?;
                    Ok((!object.is_null()).then_some(object))
                },
            ),
        }
    }
}

impl Member {
    fn generate(&self, index: usize) -> (Tokens, Tokens, Tokens) {
        let slot = format_ident!("member_{index}");
        let descriptor_name = format_ident!("DESCRIPTOR_{index}");
        let name = self.name.to_string();
        let rust_name = &self.rust_name;
        let (id_type, lookup, binding, target) = match (&self.kind, self.is_static) {
            (Kind::Method(_), true) => (
                "JStaticMethodID",
                "get_static_method_id",
                quote!(self),
                quote!(&*class),
            ),
            (Kind::Method(_), false) => (
                "JMethodID",
                "get_method_id",
                quote!(self.binding),
                quote!(self.object),
            ),
            (Kind::Field { .. }, true) => (
                "JStaticFieldID",
                "get_static_field_id",
                quote!(self),
                quote!(&*class),
            ),
            (Kind::Field { .. }, false) => (
                "JFieldID",
                "get_field_id",
                quote!(self.binding),
                quote!(self.object),
            ),
        };
        let id_type = format_ident!("{id_type}");
        let lookup = format_ident!("{lookup}");
        let object_count = match &self.kind {
            Kind::Method(args) => args
                .iter()
                .filter(|(ty, _)| matches!(ty, Type::Object(_)))
                .count(),
            Kind::Field { writable } => {
                usize::from(*writable && matches!(self.ty, Type::Object(_)))
            }
        };
        let slot_type = quote!(runtime::Member<jni::ids::#id_type, #object_count>);
        let result_type = self.ty.descriptor();
        let (descriptor, signature_type) = if let Kind::Method(args) = &self.kind {
            let parameters: String = args.iter().map(|(ty, _)| ty.descriptor()).collect();
            (
                format!("({parameters}){result_type}"),
                quote!(jni::signature::MethodSignature<'static, 'static>),
            )
        } else {
            (result_type, quote!(jni::signature::FieldSignature<'static>))
        };
        let declaration = quote! {
            static #descriptor_name: runtime::Descriptor<#signature_type> = runtime::Descriptor {
                name: jni::jni_str!(jni = jni, #name),
                signature: jni::jni_sig!(jni = jni, #descriptor),
            };
        };
        let resolve = quote! {
            let class = #binding.class.promote(env)?;
            let member = &#binding.#slot;
            let id = member.id(|| {
                env.#lookup(&*class, #descriptor_name.name, &#descriptor_name.signature)
            })?;
        };
        let (result, convert) = self.ty.output();
        let accessors = match &self.kind {
            Kind::Method(args) => {
                let parameters = args.iter().map(|(ty, name)| {
                    let ty = ty.parameter();
                    quote!(#name: #ty)
                });
                let checks = args
                    .iter()
                    .filter(|(ty, _)| matches!(ty, Type::Object(_)))
                    .enumerate()
                    .map(|(index, (ty, name))| ty.check(name, index));
                let values = args.iter().map(|(ty, name)| ty.argument(name));
                let call = if self.is_static {
                    quote!(call_static_method_unchecked)
                } else {
                    quote!(call_method_unchecked)
                };
                quote! {
                    #[allow(non_snake_case)]
                    pub fn #rust_name<'local>(&self, env: &mut jni::Env<'local>, #(#parameters),*)
                        -> jni::errors::Result<#result>
                    {
                        #resolve
                        #(#checks)*
                        // The signature and arguments come from the same declaration.
                        // The receiver was checked at bind time and class is still live.
                        let value = unsafe {
                            env.#call(#target, id, #descriptor_name.signature.ret(), &[#(#values.as_jni()),*])?
                        };
                        #convert
                    }
                }
            }
            Kind::Field { writable } => {
                let getter = format_ident!("get_{rust_name}");
                let setter = format_ident!("set_{rust_name}");
                let (get, set) = if self.is_static {
                    (
                        quote!(get_static_field_unchecked),
                        quote!(set_static_field_unchecked),
                    )
                } else {
                    (quote!(get_field_unchecked), quote!(set_field_unchecked))
                };
                let write = writable.then(|| {
                    let ty = self.ty.parameter();
                    let value = format_ident!("value");
                    let check = self.ty.check(&value, 0);
                    let argument = self.ty.argument(&value);
                    quote! {
                        #[allow(non_snake_case)]
                        pub fn #setter(&self, env: &mut jni::Env<'_>, value: #ty) -> jni::errors::Result<()> {
                            #resolve
                            #check
                            // The field ID and value share a declaration and a live class.
                            unsafe { env.#set(#target, id, #argument) }
                        }
                    }
                });
                quote! {
                    #[allow(non_snake_case)]
                    pub fn #getter<'local>(&self, env: &mut jni::Env<'local>) -> jni::errors::Result<#result> {
                        #resolve
                        // The ID and field type come from the same live class and declaration.
                        let value = unsafe { env.#get(#target, id, #descriptor_name.signature.ty())? };
                        #convert
                    }
                    #write
                }
            }
        };
        (declaration, quote!(#slot: #slot_type), accessors)
    }
}

impl Class {
    fn generate(&self) -> Result<Tokens> {
        let runtime = match crate_name("kale-jni") {
            Ok(FoundCrate::Itself) => quote!(::kale_jni),
            Ok(FoundCrate::Name(name)) => {
                let ident = format_ident!("{name}");
                quote!(::#ident)
            }
            Err(error) => return Err(Error::new(self.rust_name.span(), error)),
        };
        let class = &self.rust_name;
        let receiver = format_ident!("{class}Ref");
        let module = format_ident!("__kale_jni_{class}");
        let name = &self.name;
        let mut declarations = Vec::new();
        let mut slots = Vec::new();
        let mut initializers = Vec::new();
        let mut statics = Vec::new();
        let mut instances = Vec::new();
        for (index, member) in self.members.iter().enumerate() {
            let (declaration, slot, accessors) = member.generate(index);
            declarations.push(declaration);
            slots.push(slot);
            let field = format_ident!("member_{index}");
            initializers.push(quote!(#field: Default::default()));
            if member.is_static {
                statics.push(accessors);
            } else {
                instances.push(accessors);
            }
        }
        Ok(quote! {
            #[allow(non_snake_case)]
            mod #module {
                use #runtime::{jni, __private as runtime};

                #(#declarations)*

                pub struct #class {
                    class: runtime::Class,
                    #(#slots,)*
                }

                impl #class {
                    pub fn load(env: &mut jni::Env<'_>, loader: &jni::refs::LoaderContext<'_, '_>)
                        -> jni::errors::Result<Self>
                    {
                        let class = runtime::Class::load(env, loader, jni::jni_str!(jni = jni, #name))?;
                        Ok(Self { class, #(#initializers,)* })
                    }

                    pub fn bind<'a>(&'a self, env: &mut jni::Env<'_>, object: &'a jni::objects::JObject<'a>)
                        -> jni::errors::Result<#receiver<'a>>
                    {
                        self.class.check_receiver(env, object)?;
                        Ok(#receiver { binding: self, object })
                    }

                    #(#statics)*
                }

                pub struct #receiver<'a> {
                    binding: &'a #class,
                    object: &'a jni::objects::JObject<'a>,
                }

                impl #receiver<'_> {
                    #(#instances)*
                }
            }

            pub use #module::{#class, #receiver};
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

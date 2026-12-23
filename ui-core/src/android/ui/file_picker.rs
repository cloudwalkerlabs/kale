use super::{ACTIVITY, platform::Android};
use crate::android::{JavaObject, callback::new_callback, java};
use crate::widgets::{FilePickResult, FilePicker, FilePickerPlatform, PickedFile};
use jni::refs::IntoAuto;
use jni::{Env, objects::JValue, strings::JNIString};
use kale_core::{SetupContext, Signal};
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read};
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;

const CLASS: &str = "io/cloudwalkerlabs/kale/KaleFilePicker";

pub(crate) fn register_class(env: &mut Env) {
    // Older Android support libraries can still host apps without a picker.
    match env.find_class(JNIString::new(CLASS)) {
        Ok(class) => java::keep_app_class(env, CLASS, &class),
        Err(_) => {
            let _ = env.exception_clear();
        }
    }
}

impl FilePickerPlatform for Android {
    fn file_picker(ctx: &SetupContext) -> FilePicker {
        let activity = ctx.use_context(&ACTIVITY).map(|activity| activity.read());
        FilePicker::new(ctx, move |complete| {
            let activity = activity
                .as_ref()
                .ok_or_else(|| io::Error::other("The file picker needs a host activity"))?;
            if java::app_class(CLASS).is_none() {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "The file picker needs an updated Kale Android library",
                ));
            }
            let request = JavaObject::construct(
                CLASS,
                "(Landroid/app/Activity;)V",
                &[JValue::Object(activity.as_obj())],
            );
            let complete = RefCell::new(Some(complete));
            let callback = new_callback({
                let request = request.clone();
                move || {
                    if let Some(complete) = complete.take() {
                        complete(pick_result(&request));
                    }
                }
            });

            let error = java::with_env(|env| {
                let error = request.call(
                    env,
                    "launch",
                    "(Landroid/app/Activity;Lio/cloudwalkerlabs/kale/NativeCallback;)Ljava/lang/String;",
                    &[JValue::Object(activity.as_obj()), JValue::Object(callback.as_obj())],
                ).l().expect("nullable launch error");
                if error.is_null() {
                    None
                } else {
                    let error = java::check(
                        env,
                        env.as_cast::<jni::objects::JString>(&error),
                        "launch error",
                    );
                    Some(java::check(env, error.try_to_string(env), "launch error"))
                }
            });
            if let Some(error) = error {
                return Err(io::Error::other(error));
            }
            Ok(Box::new(move || request.call_void("abandon", "()V", &[])))
        })
    }
}

fn pick_result(request: &JavaObject) -> FilePickResult {
    let error = request.try_call_string("error").map_err(io::Error::other)?;
    if let Some(error) = error {
        return Err(io::Error::other(error));
    }
    let document = request.call_object(
        "document",
        "()Lio/cloudwalkerlabs/kale/KaleFilePicker$Document;",
        &[],
    );
    Ok(document.map(|document| {
        let name = document
            .try_call_string("displayName")
            .ok()
            .flatten()
            .unwrap_or_else(|| "Selected document".into());

        PickedFile::new(name, move || AndroidDocumentReader::open(&document))
    }))
}

struct AndroidDocumentReader {
    document: JavaObject,
    file: ManuallyDrop<File>,
}

impl AndroidDocumentReader {
    fn open(document: &JavaObject) -> io::Result<Self> {
        let open_document = java::with_env(|env| -> jni::errors::Result<Option<JavaObject>> {
            let object = document
                .try_call(
                    env,
                    "open",
                    "()Lio/cloudwalkerlabs/kale/KaleFilePicker$OpenDocument;",
                    &[],
                )?
                .l()?;
            if object.is_null() {
                return Ok(None);
            }
            let object = object.auto();
            Ok(Some(JavaObject::new(env, &object)))
        })
        .map_err(|error| io::Error::other(format!("Could not open the document: {error}")))?
        .ok_or_else(|| io::Error::other("The document provider returned no descriptor"))?;

        let fd = match java::with_env(|env| open_document.try_call(env, "fd", "()I", &[])?.i()) {
            Ok(fd) if fd >= 0 => fd,
            Ok(_) => {
                close_open_document(&open_document);
                return Err(io::Error::other(
                    "The document provider returned an invalid descriptor",
                ));
            }
            Err(error) => {
                close_open_document(&open_document);
                return Err(io::Error::other(format!(
                    "Could not read the document descriptor: {error}"
                )));
            }
        };

        // SAFETY: `fd` is owned by `open_document`'s `ParcelFileDescriptor`,
        // which stays alive for the lifetime of `AndroidDocumentReader` and is
        // closed in `Drop`. Wrapping `File` in `ManuallyDrop` ensures Rust
        // never closes `fd` directly.
        let file = ManuallyDrop::new(unsafe { File::from_raw_fd(fd) });
        Ok(Self {
            document: open_document,
            file,
        })
    }

    fn check_error(&self) -> io::Result<()> {
        match self.document.try_call_string("checkError") {
            Ok(None) => Ok(()),
            Ok(Some(message)) => Err(io::Error::other(format!(
                "The document provider reported an error: {message}"
            ))),
            Err(error) => Err(io::Error::other(format!(
                "Could not verify document completion: {error}"
            ))),
        }
    }
}

impl Read for AndroidDocumentReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let bytes_read = self.file.read(buf)?;
        if bytes_read == 0 && !buf.is_empty() {
            self.check_error()?;
        }
        Ok(bytes_read)
    }
}

impl Drop for AndroidDocumentReader {
    fn drop(&mut self) {
        close_open_document(&self.document);
    }
}

fn close_open_document(document: &JavaObject) {
    java::with_env(|env| {
        let _ = document.try_call(env, "close", "()V", &[]);
    });
}

use super::{ACTIVITY, platform::Android};
use crate::android::bindings::{FilePickerDocument, FilePickerOpenDocument, KaleFilePicker};
use crate::android::{JavaObject, callback::new_callback, java};
use crate::widgets::{FilePickResult, FilePicker, FilePickerPlatform, PickedFile};
use jni::refs::IntoAuto;
use kale_core::{SetupContext, Signal};
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read};
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;

impl FilePickerPlatform for Android {
    fn file_picker(ctx: &SetupContext) -> FilePicker {
        let activity = ctx.use_context(&ACTIVITY).map(|activity| activity.read());
        FilePicker::new(ctx, move |complete| {
            let activity = activity
                .as_ref()
                .ok_or_else(|| io::Error::other("The file picker needs a host activity"))?;
            let binding =
                java::with_env(java::try_app_binding::<KaleFilePicker>).ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::Unsupported,
                        "The file picker needs an updated Kale Android library",
                    )
                })?;
            let request = java::with_env_checked("KaleFilePicker.<init>", |env| {
                let obj = binding.new(env, activity.as_obj())?.auto();
                Ok(JavaObject::new(env, &obj))
            });
            let complete = RefCell::new(Some(complete));
            let callback = new_callback({
                let request = request.clone();
                move || {
                    if let Some(complete) = complete.take() {
                        complete(pick_result(&request));
                    }
                }
            });

            let error = java::with_env_checked("KaleFilePicker.launch", |env| {
                let receiver = binding.bind(env, request.as_obj())?;
                let error = receiver.launch(env, activity.as_obj(), callback.as_obj())?;
                error
                    .map(|error| error.auto().try_to_string(env))
                    .transpose()
            });
            if let Some(error) = error {
                return Err(io::Error::other(error));
            }
            Ok(Box::new(move || {
                java::with_env_checked("KaleFilePicker.abandon", |env| {
                    let binding = java::object_binding::<KaleFilePicker>(env, &request)?;
                    binding.bind(env, request.as_obj())?.abandon(env)
                });
            }))
        })
    }
}

fn pick_result(request: &JavaObject) -> FilePickResult {
    let (error, document) = java::with_env(|env| -> jni::errors::Result<_> {
        let binding = java::object_binding::<KaleFilePicker>(env, request)?;
        let receiver = binding.bind(env, request.as_obj())?;
        let error = match receiver.error(env)? {
            Some(error) => Some(error.auto().try_to_string(env)?),
            None => None,
        };
        if let Some(error) = error {
            return Ok((Some(error), None));
        }
        let document = receiver
            .document(env)?
            .and_then(|obj| JavaObject::from_local(env, obj));
        Ok((None, document))
    })
    .map_err(io::Error::other)?;

    if let Some(error) = error {
        return Err(io::Error::other(error));
    }
    Ok(document.map(|document| {
        let name = java::with_env(|env| -> jni::errors::Result<Option<String>> {
            let binding = java::object_binding::<FilePickerDocument>(env, &document)?;
            let receiver = binding.bind(env, document.as_obj())?;
            Ok(match receiver.displayName(env)? {
                Some(name) => Some(name.auto().try_to_string(env)?),
                None => None,
            })
        })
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
            let binding = java::object_binding::<FilePickerDocument>(env, &document)?;
            let receiver = binding.bind(env, document.as_obj())?;
            let res = receiver.open(env);
            let result = java::clear_exception(env, res)?;
            Ok(result.and_then(|obj| JavaObject::from_local(env, obj)))
        })
        .map_err(|error| io::Error::other(format!("Could not open the document: {error}")))?
        .ok_or_else(|| io::Error::other("The document provider returned no descriptor"))?;

        let fd = match java::with_env(|env| -> jni::errors::Result<i32> {
            let binding = java::object_binding::<FilePickerOpenDocument>(env, &open_document)?;
            let receiver = binding.bind(env, open_document.as_obj())?;
            let res = receiver.fd(env);
            java::clear_exception(env, res)
        }) {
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
        let result = java::with_env(|env| -> jni::errors::Result<Option<String>> {
            let binding = java::object_binding::<FilePickerOpenDocument>(env, &self.document)?;
            let receiver = binding.bind(env, self.document.as_obj())?;
            let res = receiver.checkError(env);
            let error = java::clear_exception(env, res)?;
            Ok(match error {
                Some(message) => Some(message.auto().try_to_string(env)?),
                None => None,
            })
        });
        match result {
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
        if let Ok(binding) = java::object_binding::<FilePickerOpenDocument>(env, document)
            && let Ok(receiver) = binding.bind(env, document.as_obj())
        {
            let res = receiver.close(env);
            let _ = java::clear_exception(env, res);
        }
    });
}

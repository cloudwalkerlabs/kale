// The native application owns the Windows App SDK and XAML resources.
use naui_winui3::Microsoft::UI::Xaml::Controls::XamlControlsResources;
use naui_winui3::Microsoft::UI::Xaml::Markup::{
    IXamlMetadataProvider, IXamlMetadataProvider_Impl, IXamlType, XmlnsDefinition,
};
use naui_winui3::Microsoft::UI::Xaml::XamlTypeInfo::XamlControlsXamlMetaDataProvider;
use naui_winui3::Microsoft::UI::Xaml::{
    Application, ApplicationInitializationCallback, IApplicationFactory, IApplicationFactory_Vtbl,
    IApplicationOverrides, IApplicationOverrides_Impl, LaunchActivatedEventArgs,
    ResourceDictionary,
};
use naui_winui3::Windows::UI::Xaml::Interop::TypeName;
use naui_winui3::{ApartmentType, ChildClass, Compose, CreateInstanceFn, bootstrap};
use windows_core::imp::WeakRefCount;
use windows_core::{HSTRING, IInspectable_Vtbl, Interface, Ref, Result, implement};

mod workspace;

#[implement(IApplicationOverrides, IXamlMetadataProvider)]
struct HostApp(XamlControlsXamlMetaDataProvider);

impl ChildClass for HostApp {
    type BaseType = Application;
    type FactoryInterface = IApplicationFactory;

    fn create_interface_fn(vtable: &IApplicationFactory_Vtbl) -> CreateInstanceFn {
        vtable.CreateInstance
    }

    fn identity_vtable(outer: &mut Self::Outer) -> &mut &'static IInspectable_Vtbl {
        &mut outer.identity
    }

    fn ref_count(outer: &Self::Outer) -> &WeakRefCount {
        &outer.count
    }

    fn into_outer(self) -> Self::Outer {
        Self::into_outer(self)
    }
}

impl IXamlMetadataProvider_Impl for HostApp_Impl {
    fn GetXamlType(&self, name: &TypeName) -> Result<IXamlType> {
        self.0.GetXamlType(name)
    }

    fn GetXamlTypeByFullName(&self, name: &HSTRING) -> Result<IXamlType> {
        self.0.GetXamlTypeByFullName(name)
    }

    fn GetXmlnsDefinitions(&self) -> Result<windows_core::Array<XmlnsDefinition>> {
        self.0.GetXmlnsDefinitions()
    }
}

impl IApplicationOverrides_Impl for HostApp_Impl {
    fn OnLaunched(&self, _: Ref<'_, LaunchActivatedEventArgs>) -> Result<()> {
        let resources = XamlControlsResources::new()?.cast::<ResourceDictionary>()?;
        Application::Current()?
            .Resources()?
            .MergedDictionaries()?
            .Append(&resources)?;
        workspace::open()
    }
}

thread_local! {
    static APP: std::cell::RefCell<Option<Application>> = const { std::cell::RefCell::new(None) };
}

pub fn run() {
    let _sdk = bootstrap::Version::ALL
        .iter()
        .find_map(|&version| bootstrap::PackageDependency::initialize(version).ok())
        .expect("Install the Windows App Runtime");
    naui_winui3::init_apartment(ApartmentType::SingleThreaded).unwrap();
    let callback = ApplicationInitializationCallback::new(|_| {
        let app = Compose::compose(HostApp(XamlControlsXamlMetaDataProvider::new()?))?;
        APP.with_borrow_mut(|slot| *slot = Some(app));
        Ok(())
    });
    Application::Start(&callback).unwrap();
    workspace::close();
    APP.with_borrow_mut(|slot| slot.take());
}

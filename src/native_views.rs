//! Native views as mod elements: macOS only, and on unless settings.json sets `native_views` to false.
//!
//! - `native_web(url)`: a system web view on an http(s) page.
//! - `native_surface(name)`: the frames another process hands over for `name`, as IOSurfaces.
//!
//! Both are [`gpui::NativeView`]s: platform views GPUI composites beneath its own drawing, so popups
//! and anything painted later cover them, and they move, clip and hide with their element. Their
//! pixels never pass through GPUI's renderer.
//!
//! A view belongs to the mod copies that show it and is detached when the last of them closes.
//!
//! Handing frames over: the app registers a mach service and writes its name to
//! `<app home>/native-surface.service`. A renderer sends it one message a frame: `msgh_id` 1, one
//! port descriptor holding the IOSurface's mach port (`IOSurfaceCreateMachPort`), then the
//! element's name as 64 NUL-padded bytes. The newest frame for a name is shown; a frame for a name
//! no mod shows is dropped.
//!
//! herdr-colony (the fork, see README.md) adds what a web view needs to sit in a pane:
//! - a click into the view makes its pane Herdr's focused pane ([`when_focused`]), and a pane
//!   that gains focus hands the keyboard to the view inside it ([`focus_within`]);
//! - links to new windows and other origins open in the system browser ([`route`]);
//! - Undo, Redo, Cut and Select All in the Edit menu, sent to the focused web view ([`edit_menu`]);
//! - no page magnification: a pinch reaches the page as WebKit gesture events.

use gpui::{AnyElement, App, Bounds, FocusHandle, Pixels, Point, Window};
use herdr_shell::{
    ArgumentDescriptor, ArgumentSchema, COMPONENT_REGISTRY_API_VERSION, ComponentArgument, ComponentDescriptor,
    ComponentMaterializer, ComponentPayload, ComponentRegistry, ConstructorDescriptor, DEFAULT_COMPONENT_MODULE,
    FrozenComponentRegistry, MaterializeRequest,
};
use std::sync::Arc;

/// What one element shows.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
enum Spec {
    Web(String),
    Surface(String),
}

impl Spec {
    /// The view's identity: mod copies naming the same page or surface share one view.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn key(&self) -> String {
        match self {
            Spec::Web(url) => format!("web:{url}"),
            Spec::Surface(name) => format!("surface:{name}"),
        }
    }
}

/// Whether a mod may create a native view here, and what to tell it when it may not.
fn admit(enabled: bool) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("native views are only supported on macOS".into());
    }
    if !enabled {
        return Err("native views are off: settings.json sets \"native_views\": false".into());
    }
    Ok(())
}

/// The person's choice. `herdr-app check` loads a mod before any settings are applied, so it reads
/// settings.json itself: a mod that uses these passes its check exactly when it would run.
fn enabled() -> bool {
    if crate::mods::checking() {
        return crate::settings::load_person().unwrap_or_default().native_views;
    }
    crate::settings::get().native_views
}

/// The same reach `fetch` has: pages over http(s), nothing local.
fn web_address(url: &str) -> Result<String, String> {
    if url.starts_with("https://") || url.starts_with("http://") {
        Ok(url.to_owned())
    } else {
        Err("native_web shows http(s) pages only".into())
    }
}

/// A frame message carries the name in 64 bytes, NUL included.
fn surface_name(name: &str) -> Result<String, String> {
    if name.is_empty() || name.len() > 63 || name.contains('\0') {
        Err("native_surface needs a name of 1 to 63 bytes".into())
    } else {
        Ok(name.to_owned())
    }
}

/// The elements mods import from the shell's component module. Declared on every platform, so
/// the typings are the same everywhere; creating one fails where it cannot work.
pub fn components() -> FrozenComponentRegistry {
    let text = |args: &[ComponentArgument]| match args.first() {
        Some(ComponentArgument::String(text)) => text.clone(),
        _ => String::new(),
    };
    let mut registry = ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).expect("the component module is free");
    registry
        .register(
            ComponentDescriptor::new("NativeWeb", Arc::new(Native))
                .with_constructors(vec![ConstructorDescriptor::new(
                    "native_web",
                    vec![ArgumentDescriptor::new("url", ArgumentSchema::String)],
                    move |args| {
                        admit(enabled())?;
                        Ok(ComponentPayload::new(Spec::Web(web_address(&text(args))?)))
                    },
                )])
                .with_documentation(
                    "An http(s) page in a system web view, composited beneath Herdr's own drawing: popups cover it, and it takes its own pointer and keyboard input. macOS only; off when settings.json sets `native_views: false`. Fills its parent unless sized.",
                ),
        )
        .expect("NativeWeb registers");
    registry
        .register(
            ComponentDescriptor::new("NativeSurface", Arc::new(Native))
                .with_constructors(vec![ConstructorDescriptor::new(
                    "native_surface",
                    vec![ArgumentDescriptor::new("name", ArgumentSchema::String)],
                    move |args| {
                        admit(enabled())?;
                        Ok(ComponentPayload::new(Spec::Surface(surface_name(&text(args))?)))
                    },
                )])
                .with_documentation(
                    "The frames another process hands over for `name` as IOSurfaces (see `native-surface.service` in the app's folder), shown without copying beneath Herdr's own drawing. It takes no input: put an element over it. macOS only; off when settings.json sets `native_views: false`. Fills its parent unless sized.",
                ),
        )
        .expect("NativeSurface registers");
    registry.freeze().expect("the native catalog freezes")
}

/// Called with the center of a native view, in window pixels, when it takes the keyboard (a
/// click into it): the window makes the pane there its focused pane.
pub fn when_focused(hook: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static) {
    #[cfg(target_os = "macos")]
    mac::when_focused(std::rc::Rc::new(hook));
    #[cfg(not(target_os = "macos"))]
    let _ = hook;
}

/// The handle that gives the keyboard to the shown web view inside `area` (a pane's bounds), if any.
pub fn focus_within(area: Bounds<Pixels>, cx: &App) -> Option<FocusHandle> {
    #[cfg(target_os = "macos")]
    return mac::focus_within(area, cx);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (area, cx);
        None
    }
}

/// Adds Undo, Redo, Cut and Select All to the Edit menu the app just built. They go to the
/// focused web view, which handles them as Safari does, and are off anywhere else.
pub fn edit_menu() {
    #[cfg(target_os = "macos")]
    if crate::settings::get().native_views {
        mac::edit_menu();
    }
}

/// Where a web view's navigation goes.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
enum Route {
    /// Loads in the view.
    Stay,
    /// Opens in the system browser (or mail app) instead.
    Browser,
    /// Goes nowhere.
    Drop,
}

/// Where a navigation to `url` goes, from a view opened on `home`. Only the page's own origin
/// stays in the view; a new window or another site opens in the browser, so a link never takes
/// the pane away from its page. Nothing else leaves the view: a `file:` link could open an app.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn route(home: Option<&str>, url: &str, new_window: bool) -> Route {
    let scheme = url.split_once(':').map(|(scheme, _)| scheme.to_ascii_lowercase()).unwrap_or_default();
    match scheme.as_str() {
        "http" | "https" if new_window => Route::Browser,
        "http" | "https" => match (home.and_then(origin), origin(url)) {
            (Some(home), Some(there)) if home != there => Route::Browser,
            _ => Route::Stay,
        },
        "mailto" => Route::Browser,
        "about" | "data" | "blob" | "javascript" if !new_window => Route::Stay,
        _ => Route::Drop,
    }
}

/// An http(s) URL's origin: scheme, host and port, with the scheme's default port left out.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" => ":80",
        "https" => ":443",
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host).to_ascii_lowercase();
    let host = host.strip_suffix(default_port).unwrap_or(&host);
    Some(format!("{scheme}://{host}"))
}

struct Native;

impl ComponentMaterializer for Native {
    fn materialize(&self, request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement> {
        #[cfg(target_os = "macos")]
        return mac::materialize(request);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = request;
            anyhow::bail!("native views are only supported on macOS")
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Route, Spec};
    use gpui::{AnyElement, App, Bounds, FocusHandle, Focusable as _, IntoElement as _, ParentElement as _, Pixels, Point, Refineable as _, Styled as _, Window, canvas, div};
    use herdr_shell::MaterializeRequest;
    use objc2::{
        class, msg_send,
        rc::Retained,
        runtime::{AnyObject, Bool, ClassBuilder, Sel},
        sel,
    };
    use std::{cell::{Cell, RefCell}, collections::HashMap, ffi::c_void, ptr::NonNull, rc::Rc};

    #[link(name = "WebKit", kind = "framework")]
    unsafe extern "C" {}

    /// One platform view and how many mod copies show it.
    struct Slot {
        native: gpui::NativeView,
        view: Retained<AnyObject>,
        window: gpui::AnyWindowHandle,
        owners: usize,
        /// A frame has been shown on it (logged once, to tell a silent renderer from a wrong name).
        framed: Cell<bool>,
        /// Where its element was last laid out, in window pixels: which pane it is in.
        bounds: Cell<Option<Bounds<Pixels>>>,
        /// Tells the window when the view takes the keyboard.
        _focus_in: gpui::Subscription,
    }

    type FocusHook = Rc<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;

    thread_local! {
        static SLOTS: RefCell<HashMap<String, Slot>> = RefCell::new(HashMap::new());
        static ON_FOCUS: RefCell<Option<FocusHook>> = const { RefCell::new(None) };
        /// One delegate serves every web view; WebKit holds delegates weakly, so this keeps it.
        static DELEGATE: Retained<AnyObject> = web_delegate();
        /// The target of the Edit items added here; menu items hold their target weakly.
        static EDIT_TARGET: Retained<AnyObject> = edit_target();
    }

    pub(super) fn when_focused(hook: FocusHook) {
        ON_FOCUS.set(Some(hook));
    }

    /// A shown web view whose element lies inside `area`.
    pub(super) fn focus_within(area: Bounds<Pixels>, cx: &App) -> Option<FocusHandle> {
        SLOTS.with_borrow(|slots| {
            slots
                .iter()
                .filter(|(key, slot)| key.starts_with("web:") && slot.bounds.get().is_some_and(|b| area.contains(&b.center())))
                .find(|(_, slot)| {
                    // SAFETY: a live NSView, read on the main thread. A view in a hidden tab is hidden.
                    let hidden: bool = unsafe { msg_send![&*slot.view, isHiddenOrHasHiddenAncestor] };
                    !hidden
                })
                .map(|(_, slot)| slot.native.focus_handle(cx))
        })
    }

    pub(super) fn materialize(mut request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement> {
        // The view asks for all of its parent. A bare block is only as tall as its content, which
        // would leave the view no height and never shown: fill the parent unless the mod sizes it.
        let mut wrapper = div().size_full();
        wrapper.style().refine(&request.take_style());
        // A check has no window to put a view in.
        if crate::mods::checking() {
            return Ok(wrapper.into_any_element());
        }
        let spec = request.payload().downcast_ref::<Spec>().ok_or_else(|| anyhow::anyhow!("not a native element"))?.clone();
        let key = spec.key();
        let effects = request.app_effects()?;
        let element = format!("native-view:{}", request.element_id());
        let laid_out = key.clone();
        let native = request.with_window_app(|window, cx| {
            let native = match attached(&key, window) {
                Some(native) => native,
                None => {
                    if matches!(spec, Spec::Surface(_)) {
                        frames::listen(cx);
                    }
                    attach(key.clone(), make_view(&spec)?, window, cx)?
                }
            };
            // Each element showing the view holds it; its hold ends when the element shows another
            // view or its mod copy closes.
            let held = key.clone();
            effects.replace(element, key.clone(), window, cx, move |_| {
                hold(&held);
                Box::new(move |_: &mut App| release(&held))
            })?;
            Ok(native)
        })?;
        // Records where the view is, so a click into it can focus its pane and its pane can focus it.
        let place = canvas(
            move |bounds, _, _| SLOTS.with_borrow(|slots| slots.get(&laid_out).map(|slot| slot.bounds.set(Some(bounds)))),
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        Ok(wrapper.child(place).child(native).into_any_element())
    }

    /// The view already attached to this window under `key`.
    fn attached(key: &str, window: &gpui::Window) -> Option<gpui::NativeView> {
        SLOTS.with_borrow(|slots| slots.get(key).filter(|slot| slot.window == window.window_handle()).map(|slot| slot.native.clone()))
    }

    /// Puts `view` in the window, hidden until its element is painted.
    pub(super) fn attach(key: String, view: Retained<AnyObject>, window: &mut gpui::Window, cx: &mut App) -> anyhow::Result<gpui::NativeView> {
        let pointer = NonNull::new(Retained::as_ptr(&view) as *mut c_void).expect("a live view");
        // SAFETY: `view` is a live NSView in no view hierarchy; GPUI retains it and owns its place.
        let native = unsafe { gpui::NativeView::new(pointer, window, cx) }?;
        // Shown for the frame or two the view trails its element after a move or resize.
        native.set_background(crate::settings::color("background"), cx);
        let focused = key.clone();
        let focus_in = window.on_focus_in(&native.focus_handle(cx), cx, move |window, cx| {
            let at = SLOTS.with_borrow(|slots| slots.get(&focused).and_then(|slot| slot.bounds.get()));
            if let (Some(at), Some(hook)) = (at, ON_FOCUS.with_borrow(Clone::clone)) {
                hook(at.center(), window, cx);
            }
        });
        SLOTS.with_borrow_mut(|slots| {
            let owners = slots.get(&key).map_or(0, |old| old.owners);
            tracing::debug!("native view attached: {key}");
            let slot = Slot { native: native.clone(), view, window: window.window_handle(), owners, framed: Cell::new(false), bounds: Cell::new(None), _focus_in: focus_in };
            slots.insert(key, slot);
        });
        Ok(native)
    }

    pub(super) fn hold(key: &str) {
        SLOTS.with_borrow_mut(|slots| {
            if let Some(slot) = slots.get_mut(key) {
                slot.owners += 1;
            }
        });
    }

    /// Ends one hold. Dropping the last one drops GPUI's handle, which takes the view out of the window.
    pub(super) fn release(key: &str) {
        SLOTS.with_borrow_mut(|slots| {
            let unheld = slots.get_mut(key).is_some_and(|slot| {
                slot.owners = slot.owners.saturating_sub(1);
                slot.owners == 0
            });
            if unheld {
                tracing::debug!("native view detached: {key}");
                slots.remove(key);
            }
        });
    }

    #[cfg(test)]
    pub(super) fn is_attached(key: &str) -> bool {
        SLOTS.with_borrow(|slots| slots.contains_key(key))
    }

    fn make_view(spec: &Spec) -> anyhow::Result<Retained<AnyObject>> {
        match spec {
            // SAFETY: plain AppKit calls on the main thread (render runs there).
            Spec::Surface(_) => unsafe {
                let view: Retained<AnyObject> = msg_send![class!(NSView), new];
                let _: () = msg_send![&*view, setWantsLayer: true];
                Ok(view)
            },
            Spec::Web(url) => {
                let class = objc2::runtime::AnyClass::get(c"WKWebView").ok_or_else(|| anyhow::anyhow!("WebKit is not available"))?;
                let text = objc2_foundation::NSString::from_str(url);
                // SAFETY: plain WebKit calls on the main thread.
                unsafe {
                    let address: *mut AnyObject = msg_send![class!(NSURL), URLWithString: &*text];
                    anyhow::ensure!(!address.is_null(), "not a URL: {url}");
                    let view: Retained<AnyObject> = msg_send![class, new];
                    // No page magnification (a bare web view's default): a pinch then reaches the
                    // page as WebKit gesture events, which a map can zoom by itself.
                    let _: () = msg_send![&*view, setAllowsMagnification: false];
                    DELEGATE.with(|delegate| {
                        let _: () = msg_send![&*view, setNavigationDelegate: &**delegate];
                        let _: () = msg_send![&*view, setUIDelegate: &**delegate];
                    });
                    let request: *mut AnyObject = msg_send![class!(NSURLRequest), requestWithURL: address];
                    let _: *mut AnyObject = msg_send![&*view, loadRequest: request];
                    Ok(view)
                }
            }
        }
    }

    /// The page a web view was opened on.
    fn home_of(web: *const AnyObject) -> Option<String> {
        SLOTS.with_borrow(|slots| {
            slots.iter().find(|(_, slot)| std::ptr::eq(Retained::as_ptr(&slot.view), web)).and_then(|(key, _)| key.strip_prefix("web:").map(str::to_owned))
        })
    }

    /// The URL a navigation action asks for, and whether it asks for a new window.
    ///
    /// SAFETY: `action` is a live `WKNavigationAction`.
    unsafe fn requested(action: *mut AnyObject) -> Option<(String, bool)> {
        unsafe {
            let target: *mut AnyObject = msg_send![action, targetFrame];
            let request: *mut AnyObject = msg_send![action, request];
            let url: *mut AnyObject = msg_send![request, URL];
            if url.is_null() {
                return None;
            }
            let text: *mut objc2_foundation::NSString = msg_send![url, absoluteString];
            Some((text.as_ref()?.to_string(), target.is_null()))
        }
    }

    /// Hands `url` to the system: the default browser, or the mail app for `mailto:`.
    fn open_outside(url: &str) {
        let text = objc2_foundation::NSString::from_str(url);
        // SAFETY: plain AppKit calls on the main thread.
        unsafe {
            let address: *mut AnyObject = msg_send![class!(NSURL), URLWithString: &*text];
            if !address.is_null() {
                let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
                let _: Bool = msg_send![workspace, openURL: address];
            }
        }
    }

    /// Follows [`super::route`] for one navigation; true when it loads in the view.
    fn follow(web: *mut AnyObject, action: *mut AnyObject) -> bool {
        // SAFETY: WebKit hands over a live action.
        let Some((url, new_window)) = (unsafe { requested(action) }) else { return false };
        // SAFETY: the action's frame, when it has one, is live; frames inside the page stay in it.
        let subframe = unsafe {
            let target: *mut AnyObject = msg_send![action, targetFrame];
            let main: bool = !target.is_null() && msg_send![target, isMainFrame];
            !target.is_null() && !main
        };
        if subframe {
            return true;
        }
        match super::route(home_of(web).as_deref(), &url, new_window) {
            Route::Stay => true,
            Route::Browser => {
                open_outside(&url);
                false
            }
            Route::Drop => false,
        }
    }

    /// The start of every Objective-C block (the Blocks ABI): what calling one needs.
    #[repr(C)]
    struct BlockHeader {
        isa: *const c_void,
        flags: i32,
        reserved: i32,
        invoke: unsafe extern "C" fn(*mut BlockHeader, isize),
    }

    /// `WKNavigationDelegate`'s `webView:decidePolicyForNavigationAction:decisionHandler:`.
    extern "C-unwind" fn decide(_: &AnyObject, _: Sel, web: *mut AnyObject, action: *mut AnyObject, handler: *mut AnyObject) {
        // WKNavigationActionPolicyCancel is 0, Allow is 1.
        let policy = isize::from(follow(web, action));
        let handler = handler.cast::<BlockHeader>();
        if !handler.is_null() {
            // SAFETY: WebKit's decision handler is a `void (^)(WKNavigationActionPolicy)` block,
            // called once with the block itself first, as the Blocks ABI has it.
            unsafe { ((*handler).invoke)(handler, policy) };
        }
    }

    /// `WKUIDelegate`'s `webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:`:
    /// a page's new window opens in the browser, never as a window of this app.
    extern "C-unwind" fn create(_: &AnyObject, _: Sel, web: *mut AnyObject, _: *mut AnyObject, action: *mut AnyObject, _: *mut AnyObject) -> *mut AnyObject {
        // SAFETY: WebKit hands over a live action.
        if let Some((url, _)) = unsafe { requested(action) }
            && super::route(home_of(web).as_deref(), &url, true) == Route::Browser
        {
            open_outside(&url);
        }
        std::ptr::null_mut()
    }

    fn web_delegate() -> Retained<AnyObject> {
        let class = objc2::runtime::AnyClass::get(c"HerdrColonyWebDelegate").unwrap_or_else(|| {
            let mut builder = ClassBuilder::new(c"HerdrColonyWebDelegate", class!(NSObject)).expect("a free class name");
            // SAFETY: the signatures match WebKit's delegate methods.
            unsafe {
                builder.add_method(
                    sel!(webView:decidePolicyForNavigationAction:decisionHandler:),
                    decide as extern "C-unwind" fn(_, _, _, _, _),
                );
                builder.add_method(
                    sel!(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:),
                    create as extern "C-unwind" fn(_, _, _, _, _, _) -> _,
                );
            }
            builder.register()
        });
        // SAFETY: a plain allocation of an NSObject subclass.
        unsafe { msg_send![class, new] }
    }

    /// Where an added Edit item's action goes: the first responder of the key window when it is a
    /// web view or inside one, or the nearest of its next responders that takes the action.
    ///
    /// GPUI's menu delegate must never see these items: its handlers only know the items it built
    /// (and, on GPUI 0.3.14, an item it doesn't know leaves its menu lock held, hanging the app).
    /// So the walk stops before the application and its delegate.
    fn edit_receiver(action: Sel) -> Option<*mut AnyObject> {
        // SAFETY: AppKit calls on the main thread, where menus are validated and sent.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let delegate: *mut AnyObject = msg_send![app, delegate];
            let window: *mut AnyObject = msg_send![app, keyWindow];
            if window.is_null() {
                return None;
            }
            let first: *mut AnyObject = msg_send![window, firstResponder];
            let web = objc2::runtime::AnyClass::get(c"WKWebView")?;
            let view = objc2::runtime::AnyClass::get(c"NSView")?;
            let mut inside = first;
            while !inside.is_null() {
                let is_web: bool = msg_send![inside, isKindOfClass: web];
                let is_view: bool = msg_send![inside, isKindOfClass: view];
                if is_web {
                    break;
                }
                inside = if is_view { msg_send![inside, superview] } else { std::ptr::null_mut() };
            }
            if inside.is_null() {
                return None;
            }
            let mut responder = first;
            while !responder.is_null() && responder != app && responder != delegate {
                let takes: bool = msg_send![responder, respondsToSelector: action];
                if takes {
                    return Some(responder);
                }
                responder = msg_send![responder, nextResponder];
            }
            None
        }
    }

    /// `undo:`, `redo:`, `cut:` and `selectAll:` from an added Edit item.
    extern "C-unwind" fn forward_edit(_: &AnyObject, action: Sel, sender: *mut AnyObject) {
        if let Some(receiver) = edit_receiver(action) {
            // SAFETY: `receiver` takes `action`, checked on this main-thread turn.
            unsafe {
                let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
                let _: Bool = msg_send![app, sendAction: action, to: receiver, from: sender];
            }
        }
    }

    /// On while a web view has the keyboard and its responder allows the action (Undo with nothing
    /// to undo is off, as in Safari).
    extern "C-unwind" fn validate_edit(_: &AnyObject, _: Sel, item: *mut AnyObject) -> Bool {
        // SAFETY: AppKit hands over a live menu item, on the main thread.
        unsafe {
            let action: Option<Sel> = msg_send![item, action];
            let Some(receiver) = action.and_then(edit_receiver) else { return Bool::NO };
            let asks: bool = msg_send![receiver, respondsToSelector: sel!(validateUserInterfaceItem:)];
            if asks { msg_send![receiver, validateUserInterfaceItem: item] } else { Bool::YES }
        }
    }

    fn edit_target() -> Retained<AnyObject> {
        let class = objc2::runtime::AnyClass::get(c"HerdrColonyEditTarget").unwrap_or_else(|| {
            let mut builder = ClassBuilder::new(c"HerdrColonyEditTarget", class!(NSObject)).expect("a free class name");
            // SAFETY: the signatures match AppKit's action and validation methods.
            unsafe {
                for action in [sel!(undo:), sel!(redo:), sel!(cut:), sel!(selectAll:)] {
                    builder.add_method(action, forward_edit as extern "C-unwind" fn(_, _, _));
                }
                builder.add_method(sel!(validateMenuItem:), validate_edit as extern "C-unwind" fn(_, _, _) -> _);
            }
            builder.register()
        });
        // SAFETY: a plain allocation of an NSObject subclass.
        unsafe { msg_send![class, new] }
    }

    /// See [`super::edit_menu`]. GPUI builds the menu bar anew each time, so this runs after each.
    pub(super) fn edit_menu() {
        const COMMAND: usize = 1 << 20;
        const SHIFT: usize = 1 << 17;
        // SAFETY: AppKit menu calls on the main thread, where the menu bar is built.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let bar: *mut AnyObject = msg_send![app, mainMenu];
            if bar.is_null() {
                return;
            }
            let edit: *mut AnyObject = msg_send![bar, itemWithTitle: &*objc2_foundation::NSString::from_str("Edit")];
            let menu: *mut AnyObject = if edit.is_null() { std::ptr::null_mut() } else { msg_send![edit, submenu] };
            if menu.is_null() {
                return;
            }
            let index_of = |action: Sel| -> isize { msg_send![menu, indexOfItemWithTarget: std::ptr::null::<AnyObject>(), andAction: action] };
            let target = EDIT_TARGET.with(|target| Retained::as_ptr(target).cast_mut());
            let added: isize = msg_send![menu, indexOfItemWithTarget: target, andAction: sel!(undo:)];
            if added >= 0 {
                return;
            }
            let insert = |title: &str, action: Sel, key: &str, modifiers: usize, at: isize| {
                let title = objc2_foundation::NSString::from_str(title);
                let key = objc2_foundation::NSString::from_str(key);
                let item: *mut AnyObject = msg_send![class!(NSMenuItem), alloc];
                let item: Retained<AnyObject> = Retained::from_raw(msg_send![item, initWithTitle: &*title, action: action, keyEquivalent: &*key]).expect("a menu item");
                let _: () = msg_send![&*item, setKeyEquivalentModifierMask: modifiers];
                // Its own target, so neither the responder chain nor GPUI's delegate is asked.
                let _: () = msg_send![&*item, setTarget: target];
                let _: () = msg_send![menu, insertItem: &*item, atIndex: at];
            };
            insert("Undo", sel!(undo:), "z", COMMAND, 0);
            insert("Redo", sel!(redo:), "z", COMMAND | SHIFT, 1);
            let separator: *mut AnyObject = msg_send![class!(NSMenuItem), separatorItem];
            let _: () = msg_send![menu, insertItem: separator, atIndex: 2isize];
            let copy = index_of(sel!(copy:));
            insert("Cut", sel!(cut:), "x", COMMAND, if copy >= 0 { copy } else { 3 });
            let paste = index_of(sel!(paste:));
            if paste >= 0 {
                insert("Select All", sel!(selectAll:), "a", COMMAND, paste + 1);
            }
        }
    }

    /// Frames for `native_surface`, handed over as mach ports (see the module's header).
    pub(super) mod frames {
        use super::{SLOTS, Spec};
        use gpui::App;
        use objc2::{class, msg_send, runtime::AnyObject};
        use std::{cell::Cell, collections::HashMap, ffi::{CStr, CString, c_char, c_void}};

        const MACH_RCV_MSG: i32 = 0x2;
        const MACH_MSGH_BITS_COMPLEX: u32 = 0x8000_0000;
        const MACH_MSG_PORT_DESCRIPTOR: u32 = 0;
        /// The one message this service takes.
        pub(in super::super) const FRAME: i32 = 1;

        /// `mach_msg_header_t`.
        #[repr(C)]
        #[allow(dead_code)]
        pub(in super::super) struct Header {
            pub bits: u32,
            pub size: u32,
            pub remote_port: u32,
            pub local_port: u32,
            pub voucher_port: u32,
            pub id: i32,
        }

        /// A frame message as it arrives: header, one port descriptor, the name, then room for
        /// the trailer the kernel appends.
        #[repr(C)]
        #[allow(dead_code)]
        pub(in super::super) struct Message {
            pub header: Header,
            pub descriptors: u32,
            pub port: u32,
            pub pad: u32,
            /// Padding (16 bits), then the port right's disposition (8) and the descriptor's type (8).
            pub port_kind: u32,
            pub name: [u8; 64],
            pub trailer: [u8; 32],
        }

        impl Message {
            /// What a sender fills in: everything before the trailer.
            pub(in super::super) const SENT: u32 = std::mem::offset_of!(Message, trailer) as u32;

            pub(in super::super) fn empty() -> Self {
                // SAFETY: every field is an integer or a byte array, for which zero is a value.
                unsafe { std::mem::zeroed() }
            }
        }

        #[link(name = "IOSurface", kind = "framework")]
        unsafe extern "C" {
            fn IOSurfaceLookupFromMachPort(port: u32) -> *mut c_void;
        }

        unsafe extern "C" {
            static bootstrap_port: u32;
            static mach_task_self_: u32;
            fn bootstrap_check_in(bootstrap: u32, name: *const c_char, port: *mut u32) -> i32;
            pub(in super::super) fn mach_msg(message: *mut Header, option: i32, send_size: u32, receive_size: u32, receive_port: u32, timeout: u32, notify: u32) -> i32;
            fn mach_msg_destroy(message: *mut Header);
            fn mach_port_deallocate(task: u32, port: u32) -> i32;
            pub(in super::super) fn CFRelease(object: *const c_void);
        }

        /// A named frame and its IOSurface, which the receiver owns one reference to.
        pub(in super::super) struct Frame {
            pub name: String,
            pub surface: *mut c_void,
        }
        // SAFETY: an IOSurface may be used and released from any thread.
        unsafe impl Send for Frame {}

        thread_local! {
            static LISTENING: Cell<bool> = const { Cell::new(false) };
        }

        /// Starts taking frames, once, when the first `native_surface` is shown.
        pub(super) fn listen(cx: &mut App) {
            if LISTENING.replace(true) {
                return;
            }
            let name = format!("dev.herdr.app.native-surface.{}", std::process::id());
            let Some(port) = register(&name) else {
                tracing::warn!("native surfaces: cannot register the mach service {name}");
                return;
            };
            if let Err(error) = std::fs::write(crate::mods::app_dir().join("native-surface.service"), &name) {
                tracing::warn!("native surfaces: cannot write the service's name: {error}");
            }
            let (tx, rx) = async_channel::unbounded();
            std::thread::spawn(move || receive(port, tx));
            cx.spawn(async move |_| {
                while let Ok(first) = rx.recv().await {
                    // A renderer can outrun the window: only the newest frame for a name is shown.
                    let mut newest: HashMap<String, Frame> = HashMap::new();
                    for frame in std::iter::once(first).chain(std::iter::from_fn(|| rx.try_recv().ok())) {
                        if let Some(older) = newest.insert(frame.name.clone(), frame) {
                            // SAFETY: this frame's own reference; nothing else holds the pointer.
                            unsafe { CFRelease(older.surface) };
                        }
                    }
                    newest.into_values().for_each(show);
                }
            })
            .detach();
        }

        /// A receive right other processes of this user find under `name`.
        pub(in super::super) fn register(name: &str) -> Option<u32> {
            let name = CString::new(name).ok()?;
            let mut port = 0;
            // SAFETY: a NUL-terminated name and room for the port; any process may register a name.
            (unsafe { bootstrap_check_in(bootstrap_port, name.as_ptr(), &mut port) } == 0).then_some(port)
        }

        /// Reads messages for as long as the port lives, passing on the frames among them.
        pub(in super::super) fn receive(port: u32, frames: async_channel::Sender<Frame>) {
            loop {
                let mut message = Message::empty();
                // SAFETY: the buffer is as large as the size given.
                if unsafe { mach_msg(&mut message.header, MACH_RCV_MSG, 0, size_of::<Message>() as u32, port, 0, 0) } != 0 {
                    return;
                }
                let Some((name, surface_port)) = parse(&message) else {
                    // SAFETY: a received message; this gives up whatever rights it carried.
                    unsafe { mach_msg_destroy(&mut message.header) };
                    continue;
                };
                // SAFETY: the message gave this task the port right, which is spent here.
                let surface = unsafe {
                    let surface = IOSurfaceLookupFromMachPort(surface_port);
                    mach_port_deallocate(mach_task_self_, surface_port);
                    surface
                };
                if !surface.is_null() && frames.send_blocking(Frame { name, surface }).is_err() {
                    return;
                }
            }
        }

        /// The name and port of a well-formed frame message.
        pub(in super::super) fn parse(message: &Message) -> Option<(String, u32)> {
            let complex = message.header.bits & MACH_MSGH_BITS_COMPLEX != 0;
            let is_port = message.port_kind >> 24 == MACH_MSG_PORT_DESCRIPTOR;
            if message.header.id != FRAME || !complex || message.descriptors != 1 || !is_port || message.header.size < Message::SENT {
                return None;
            }
            let name = CStr::from_bytes_until_nul(&message.name).ok()?.to_str().ok()?;
            (!name.is_empty()).then(|| (name.to_owned(), message.port))
        }

        /// Puts a frame on its view's layer, which the window server then shows as it is.
        fn show(frame: Frame) {
            SLOTS.with_borrow(|slots| {
                let Some(slot) = slots.get(&Spec::Surface(frame.name.clone()).key()) else { return };
                if !slot.framed.replace(true) {
                    tracing::debug!("native surface {}: first frame", frame.name);
                }
                // SAFETY: main thread; the layer is the view's own, and an IOSurface is layer contents.
                unsafe {
                    let layer: *mut AnyObject = msg_send![&*slot.view, layer];
                    if !layer.is_null() {
                        let _: () = msg_send![class!(CATransaction), begin];
                        let _: () = msg_send![class!(CATransaction), setDisableActions: true];
                        let _: () = msg_send![layer, setContents: frame.surface as *mut AnyObject];
                        let _: () = msg_send![class!(CATransaction), commit];
                    }
                }
            });
            // SAFETY: this frame's own reference; the layer keeps one of its own.
            unsafe { CFRelease(frame.surface) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_declares_both_elements() {
        let types = herdr_shell::type_declarations(&components());
        assert!(types.contains("native_web"), "native_web is missing from the typings");
        assert!(types.contains("native_surface"), "native_surface is missing from the typings");
    }

    #[test]
    fn elements_are_refused_where_they_cannot_work_and_until_enabled() {
        if cfg!(target_os = "macos") {
            assert_eq!(admit(true), Ok(()));
            assert!(admit(false).unwrap_err().contains("native_views"));
        } else {
            for enabled in [false, true] {
                assert!(admit(enabled).unwrap_err().contains("macOS"));
            }
        }
        // On unless the person turns it off.
        assert!(crate::settings::Person::default().native_views);
    }

    #[test]
    fn a_web_view_takes_pages_and_a_surface_takes_a_short_name() {
        assert!(web_address("https://example.com/a").is_ok());
        for refused in ["file:///etc/hosts", "javascript:alert(1)", "example.com", ""] {
            assert!(web_address(refused).is_err(), "{refused:?} was taken");
        }
        assert!(surface_name("cad:dock").is_ok());
        assert!(surface_name("").is_err());
        assert!(surface_name(&"n".repeat(64)).is_err());
    }

    #[test]
    fn only_the_pages_own_origin_stays_in_the_view() {
        let home = Some("http://127.0.0.1:4320/#token=abc");
        // The page's own links and reloads stay.
        assert_eq!(route(home, "http://127.0.0.1:4320/api/world", false), Route::Stay);
        assert_eq!(route(home, "HTTP://127.0.0.1:4320", false), Route::Stay);
        // A new window, even on the same origin, and another site go to the browser.
        assert_eq!(route(home, "http://127.0.0.1:4320/other", true), Route::Browser);
        assert_eq!(route(home, "https://github.com/o/r/pull/1", false), Route::Browser);
        assert_eq!(route(home, "https://github.com/o/r/pull/1", true), Route::Browser);
        assert_eq!(route(home, "http://localhost:4320/", false), Route::Browser, "another host is another origin");
        assert_eq!(route(home, "http://127.0.0.1:4321/", false), Route::Browser, "another port is another origin");
        assert_eq!(route(home, "mailto:a@example.com", false), Route::Browser);
        // What the page builds itself stays; nothing local leaves the view.
        assert_eq!(route(home, "about:blank", false), Route::Stay);
        assert_eq!(route(home, "blob:http://127.0.0.1:4320/x", false), Route::Stay);
        assert_eq!(route(home, "about:blank", true), Route::Drop);
        assert_eq!(route(home, "file:///Applications/Calculator.app", false), Route::Drop);
        assert_eq!(route(home, "file:///etc/hosts", true), Route::Drop);
        // A view whose page is unknown keeps its navigations.
        assert_eq!(route(None, "https://example.com/", false), Route::Stay);
    }

    #[test]
    fn an_origin_is_scheme_host_and_port() {
        assert_eq!(origin("https://Example.com/a?b#c").as_deref(), Some("https://example.com"));
        assert_eq!(origin("https://example.com:443/").as_deref(), Some("https://example.com"));
        assert_eq!(origin("http://example.com:80").as_deref(), Some("http://example.com"));
        assert_eq!(origin("http://user:pw@example.com:8080/").as_deref(), Some("http://example.com:8080"));
        assert_eq!(origin("http://127.0.0.1:4320#token=x").as_deref(), Some("http://127.0.0.1:4320"));
        assert_eq!(origin("file:///etc/hosts"), None);
        assert_eq!(origin("mailto:a@example.com"), None);
    }

    #[cfg(target_os = "macos")]
    #[gpui::test]
    fn a_view_is_detached_when_the_last_mod_copy_showing_it_closes(cx: &mut gpui::TestAppContext) {
        use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};

        let context = cx.add_empty_window();
        context.update(|window, cx| {
            // Any object stands in for the view: the test window never touches it.
            // SAFETY: a plain allocation.
            let view: Retained<AnyObject> = unsafe { msg_send![class!(NSObject), new] };
            mac::attach("surface:test".into(), view, window, cx).unwrap();
        });
        mac::hold("surface:test");
        mac::hold("surface:test");
        mac::release("surface:test");
        assert!(mac::is_attached("surface:test"), "one mod copy still shows it");
        mac::release("surface:test");
        assert!(!mac::is_attached("surface:test"), "nothing shows it any more");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn only_a_well_formed_frame_message_is_read() {
        use mac::frames::{FRAME, Message, parse};

        let mut message = Message::empty();
        message.header.bits = 0x8000_0000;
        message.header.size = Message::SENT;
        message.header.id = FRAME;
        message.descriptors = 1;
        message.port = 7;
        message.name[..8].copy_from_slice(b"cad:dock");
        assert_eq!(parse(&message), Some(("cad:dock".to_owned(), 7)));

        message.header.id = 2;
        assert_eq!(parse(&message), None, "another message id");
        message.header.id = FRAME;
        message.header.bits = 0;
        assert_eq!(parse(&message), None, "no port descriptor");
        message.header.bits = 0x8000_0000;
        message.name = [b'n'; 64];
        assert_eq!(parse(&message), None, "a name with no end");
        message.name = [0; 64];
        assert_eq!(parse(&message), None, "no name");
    }

    /// The whole handoff inside one process: an IOSurface goes out as a mach port and comes back
    /// as the frame the app would show.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_surface_handed_over_as_a_mach_port_arrives_with_its_name() {
        use mac::frames::{CFRelease, FRAME, Message, mach_msg, receive, register};
        use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
        use std::ffi::c_void;

        #[link(name = "IOSurface", kind = "framework")]
        unsafe extern "C" {
            fn IOSurfaceCreate(properties: *const c_void) -> *mut c_void;
            fn IOSurfaceCreateMachPort(surface: *mut c_void) -> u32;
        }
        const MACH_SEND_MSG: i32 = 0x1;
        const MACH_MSG_TYPE_MOVE_SEND: u32 = 17;
        const MACH_MSG_TYPE_MAKE_SEND: u32 = 20;

        let port = register(&format!("dev.herdr.app.native-surface.test.{}", std::process::id())).expect("a mach service");
        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || receive(port, tx));

        // SAFETY: plain Foundation and IOSurface calls with valid arguments.
        let surface = unsafe {
            let properties: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), new];
            for key in ["IOSurfaceWidth", "IOSurfaceHeight", "IOSurfaceBytesPerElement"] {
                let four: *mut AnyObject = msg_send![class!(NSNumber), numberWithInt: 4i32];
                let _: () = msg_send![&*properties, setObject: four, forKey: &*objc2_foundation::NSString::from_str(key)];
            }
            IOSurfaceCreate(Retained::as_ptr(&properties).cast())
        };
        assert!(!surface.is_null(), "no IOSurface");

        let mut message = Message::empty();
        message.header.bits = 0x8000_0000 | MACH_MSG_TYPE_MAKE_SEND;
        message.header.size = Message::SENT;
        message.header.remote_port = port;
        message.header.id = FRAME;
        message.descriptors = 1;
        // SAFETY: a live surface; the send right moves into the message.
        message.port = unsafe { IOSurfaceCreateMachPort(surface) };
        message.port_kind = MACH_MSG_TYPE_MOVE_SEND << 16;
        message.name[..4].copy_from_slice(b"test");
        // SAFETY: a complete message of the size given.
        assert_eq!(unsafe { mach_msg(&mut message.header, MACH_SEND_MSG, Message::SENT, 0, 0, 0, 0) }, 0, "the message was not sent");

        let frame = rx.recv_blocking().expect("a frame");
        assert_eq!(frame.name, "test");
        assert!(!frame.surface.is_null());
        // SAFETY: the frame's reference and the one `IOSurfaceCreate` returned.
        unsafe {
            CFRelease(frame.surface);
            CFRelease(surface);
        }
    }
}

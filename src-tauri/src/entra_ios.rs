//! iPad/iPhone: Anmeldeseite von Microsoft (Entra ID) als Blatt über der App, in einem eigenen WKWebView.
//! Die Weiterleitung auf `entra::REDIRECT` wird abgefangen (wie `on_navigation` auf dem Desktop), nie geladen.
//! Über die Objective-C-Schnittstelle (objc2) wie src/folders.rs, ohne Swift-Teil.

use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};
use objc2_foundation::NSString;
use std::sync::Mutex;

type Reply = tokio::sync::oneshot::Sender<Result<String, String>>;

/// Laufende Anmeldung: Antwortkanal und das gezeigte Blatt (View-Controller, behalten).
static RUN: Mutex<Option<(Reply, usize)>> = Mutex::new(None);
static DELEGATE: Mutex<usize> = Mutex::new(0);

const CANCEL: isize = 0; // WKNavigationActionPolicyCancel
const ALLOW: isize = 1; // WKNavigationActionPolicyAllow

fn finish(r: Result<String, String>, dismiss: bool) {
    let Some((tx, vc)) = RUN.lock().unwrap().take() else { return };
    let _ = tx.send(r);
    unsafe {
        let vc = vc as *mut AnyObject;
        if dismiss {
            let _: () = msg_send![vc, dismissViewControllerAnimated: Bool::YES, completion: std::ptr::null_mut::<AnyObject>()];
        }
        let _: () = msg_send![vc, release];
    }
}

extern "C-unwind" fn decide(_this: *mut AnyObject, _cmd: Sel, _web: *mut AnyObject, action: *mut AnyObject, handler: &block2::DynBlock<dyn Fn(isize)>) {
    let target = unsafe {
        let req: *mut AnyObject = msg_send![action, request];
        let url: *mut AnyObject = if req.is_null() { std::ptr::null_mut() } else { msg_send![req, URL] };
        let s: *mut AnyObject = if url.is_null() { std::ptr::null_mut() } else { msg_send![url, absoluteString] };
        s.cast::<NSString>().as_ref().map(|s| s.to_string())
    };
    match target.as_deref().and_then(|t| url::Url::parse(t).ok()).and_then(|u| crate::entra::redirect_code(&u)) {
        Some(r) => {
            handler.call((CANCEL,));
            finish(r, true);
        }
        None => handler.call((ALLOW,)),
    }
}

/// Blatt nach unten weggewischt: abgebrochen.
extern "C-unwind" fn dismissed(_this: *mut AnyObject, _cmd: Sel, _presentation: *mut AnyObject) {
    finish(Err("Anmeldung abgebrochen.".into()), false);
}

/// Delegate-Klasse einmal anlegen; die Instanz bleibt (WKWebView und Präsentation halten sie nur schwach).
unsafe fn delegate() -> *mut AnyObject {
    let mut d = DELEGATE.lock().unwrap();
    if *d == 0 {
        unsafe {
            let Some(b) = ClassBuilder::new(c"SesamEntraDelegate", class!(NSObject)) else { return std::ptr::null_mut() };
            let cls = b.register() as *const AnyClass as *mut AnyClass;
            let decide: objc2::runtime::Imp = std::mem::transmute(decide as extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject, &block2::DynBlock<dyn Fn(isize)>));
            let gone: objc2::runtime::Imp = std::mem::transmute(dismissed as extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject));
            objc2::ffi::class_addMethod(cls, sel!(webView:decidePolicyForNavigationAction:decisionHandler:), decide, c"v@:@@@?".as_ptr());
            objc2::ffi::class_addMethod(cls, sel!(presentationControllerDidDismiss:), gone, c"v@:@".as_ptr());
            let obj: *mut AnyObject = msg_send![&*cls, new];
            *d = obj as usize;
        }
    }
    *d as *mut AnyObject
}

/// Auf dem Hauptthread aufrufen (`web` = WKWebView der App). Antwort: Code aus der Weiterleitung oder Fehler.
pub unsafe fn present(web: *mut AnyObject, url: &str, tx: Reply) {
    if RUN.lock().unwrap().is_some() {
        let _ = tx.send(Err("Es läuft schon eine Anmeldung.".into()));
        return;
    }
    unsafe {
        let win: *mut AnyObject = msg_send![web, window];
        let mut top: *mut AnyObject = if win.is_null() { std::ptr::null_mut() } else { msg_send![win, rootViewController] };
        if top.is_null() {
            let _ = tx.send(Err("Anmeldefenster nicht verfügbar".into()));
            return;
        }
        loop {
            let next: *mut AnyObject = msg_send![top, presentedViewController];
            if next.is_null() {
                break;
            }
            top = next;
        }
        let nsurl: *mut AnyObject = msg_send![class!(NSURL), URLWithString: &*NSString::from_str(url)];
        if nsurl.is_null() {
            let _ = tx.send(Err("Ungültige Anmeldeadresse".into()));
            return;
        }
        let d = delegate();
        // Eigener Datenspeicher nur für diese Anmeldung: keine Cookies der App, nichts bleibt liegen.
        let conf: *mut AnyObject = msg_send![class!(WKWebViewConfiguration), new];
        let store: *mut AnyObject = msg_send![class!(WKWebsiteDataStore), nonPersistentDataStore];
        let _: () = msg_send![conf, setWebsiteDataStore: store];
        let view: *mut AnyObject = msg_send![class!(WKWebView), alloc];
        let view: *mut AnyObject = msg_send![view, initWithFrame: objc2_core_foundation::CGRect::default(), configuration: conf];
        let _: () = msg_send![conf, release];
        let _: () = msg_send![view, setNavigationDelegate: d];
        let vc: *mut AnyObject = msg_send![class!(UIViewController), new];
        let _: () = msg_send![vc, setView: view];
        let _: () = msg_send![view, release];
        let title = NSString::from_str("Mit Microsoft anmelden");
        let _: () = msg_send![vc, setTitle: &*title];
        let req: *mut AnyObject = msg_send![class!(NSURLRequest), requestWithURL: nsurl];
        let _: *mut AnyObject = msg_send![view, loadRequest: req];
        *RUN.lock().unwrap() = Some((tx, vc as usize));
        let _: () = msg_send![top, presentViewController: vc, animated: Bool::YES, completion: std::ptr::null_mut::<AnyObject>()];
        let pc: *mut AnyObject = msg_send![vc, presentationController];
        if !pc.is_null() {
            let _: () = msg_send![pc, setDelegate: d];
        }
    }
}

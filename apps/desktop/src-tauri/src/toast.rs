//! For one commit, and out again with the next: a notification that is kept,
//! to see what Windows says of it once it has left the screen.

use parking_lot::Mutex;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{
    ToastDismissedEventArgs, ToastFailedEventArgs, ToastNotification, ToastNotificationManager,
};
use windows::core::{HSTRING, IInspectable, Result};

/// What was shown, held as long as the program runs.
static KEPT: Mutex<Vec<ToastNotification>> = Mutex::new(Vec::new());

const FRAME: &str = "<toast><visual><binding template='ToastGeneric'><text/><text/></binding></visual><audio silent='true'/></toast>";

pub fn show(id: &str, title: &str, body: &str, clicked: impl Fn() + Send + 'static) -> Result<()> {
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(FRAME))?;
    let texts = xml.GetElementsByTagName(&HSTRING::from("text"))?;
    texts.Item(0)?.SetInnerText(&HSTRING::from(title))?;
    texts.Item(1)?.SetInnerText(&HSTRING::from(body))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_, _| {
            tracing::info!("by hand: the kept notification was clicked");
            clicked();
            Ok(())
        },
    ))?;
    toast.Dismissed(&TypedEventHandler::<
        ToastNotification,
        ToastDismissedEventArgs,
    >::new(move |_, args| {
        let reason = args.ok().and_then(ToastDismissedEventArgs::Reason);
        tracing::info!(?reason, "by hand: the kept notification left the screen");
        Ok(())
    }))?;
    toast.Failed(
        &TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(move |_, args| {
            let code = args.ok().and_then(ToastFailedEventArgs::ErrorCode);
            tracing::info!(?code, "by hand: the kept notification failed");
            Ok(())
        }),
    )?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id))?.Show(&toast)?;
    KEPT.lock().push(toast);
    Ok(())
}

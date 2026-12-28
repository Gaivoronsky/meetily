//! A small card in the corner of the screen. It is a native panel, because only a panel can appear
//! over a full-screen call and be clicked without taking the focus from it.

use super::apps::CallApp;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::{NSArray, NSEdgeInsets, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::AppHandle;

const MARGIN: f64 = 16.0;
const WIDTH: f64 = 340.0;
pub const SECONDS_TO_STOP: u32 = 9;

pub fn stopping_in(seconds: u32) -> String {
    format!("The recording stops in {} {}.", seconds, if seconds == 1 { "second" } else { "seconds" })
}

#[derive(Debug, Clone)]
pub enum Card {
    /// A meeting in the calendar begins. It may have a link to the call.
    Upcoming(CallApp, Option<String>),
    Offer(CallApp),
    Starting(CallApp),
    Recording(CallApp),
    Ended(CallApp),
    /// The recording stops by itself
    Stopping(CallApp),
    /// With the reason
    Failed(CallApp, String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Record,
    Stop,
    Dismiss,
    /// Do not offer calls of this app again.
    Never,
    /// Open the main window.
    Open,
}

const ANSWERS: [Answer; 5] = [Answer::Record, Answer::Stop, Answer::Dismiss, Answer::Never, Answer::Open];

impl Card {
    pub fn call(&self) -> &CallApp {
        match self {
            Self::Upcoming(call, _) | Self::Offer(call) | Self::Starting(call) | Self::Recording(call) | Self::Ended(call) | Self::Stopping(call) | Self::Failed(call, _) => call,
        }
    }

    fn texts(&self) -> (String, String) {
        let app = &self.call().name;
        match self {
            Self::Upcoming(_, Some(link)) => (app.clone(), format!("It begins now at {}. Record it with Meetily?", crate::calendar::Meeting::site(link))),
            Self::Upcoming(_, None) => (app.clone(), "It begins now. Record it with Meetily?".into()),
            Self::Offer(_) => (format!("Call in {}", app), "Record and transcribe it with Meetily?".into()),
            Self::Starting(_) => ("Starting to record...".into(), "Meetily".into()),
            Self::Recording(_) => ("Recording".into(), "Stop it from the Meetily icon in the menu bar.".into()),
            Self::Ended(_) => (format!("The call in {} has ended", app), "Meetily is still recording.".into()),
            Self::Stopping(_) => (format!("The call in {} has ended", app), stopping_in(SECONDS_TO_STOP)),
            Self::Failed(_, reason) => ("The recording did not start".into(), reason.clone()),
        }
    }

    /// The last button is the suggested one.
    fn buttons(&self) -> Vec<(String, Answer)> {
        let button = |title: &str, answer| (title.to_string(), answer);
        match self {
            Self::Upcoming(_, link) => vec![
                button("Not Now", Answer::Dismiss),
                button(if link.is_some() { "Join and Record" } else { "Record" }, Answer::Record),
            ],
            Self::Offer(call) => vec![
                (format!("Never for {}", call.name), Answer::Never),
                button("Not Now", Answer::Dismiss),
                button("Record", Answer::Record),
            ],
            Self::Ended(_) => vec![button("Keep Recording", Answer::Dismiss), button("Stop and Save", Answer::Stop)],
            Self::Stopping(_) => vec![button("Keep Recording", Answer::Dismiss), button("Stop Now", Answer::Stop)],
            Self::Failed(..) => vec![button("Close", Answer::Dismiss), button("Open Meetily", Answer::Open)],
            Self::Starting(_) | Self::Recording(_) => Vec::new(),
        }
    }
}

type OnAnswer = Box<dyn Fn(Answer)>;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MeetilyCallCardTarget"]
    #[ivars = OnAnswer]
    struct ClickTarget;

    impl ClickTarget {
        #[unsafe(method(clicked:))]
        fn clicked(&self, sender: &NSButton) {
            if let Some(answer) = ANSWERS.get(sender.tag() as usize) {
                (self.ivars())(*answer);
            }
        }
    }

    unsafe impl NSObjectProtocol for ClickTarget {}
);

impl ClickTarget {
    fn new(mtm: MainThreadMarker, on_answer: OnAnswer) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(on_answer);
        unsafe { msg_send![super(this), init] }
    }
}

struct Shown {
    number: u64,
    panel: Retained<NSPanel>,
    subtitle: Retained<NSTextField>,
    /// Buttons do not keep their target.
    _target: Retained<ClickTarget>,
}

thread_local! {
    /// Only used on the main thread
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
}
static NEXT_NUMBER: AtomicU64 = AtomicU64::new(1);
static SHOWN_NUMBER: AtomicU64 = AtomicU64::new(0);

/// Replace the card. The result identifies it for [`hide_if_shown`].
pub fn show(app: &AppHandle, card: Card, on_answer: impl Fn(Answer) + Send + 'static) -> u64 {
    let number = NEXT_NUMBER.fetch_add(1, Ordering::SeqCst);
    SHOWN_NUMBER.store(number, Ordering::SeqCst);
    let _ = app.run_on_main_thread(move || {
        // A newer card or its removal may already be on the way.
        if SHOWN_NUMBER.load(Ordering::SeqCst) != number {
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else { return };
        let target = ClickTarget::new(mtm, Box::new(on_answer));
        let (panel, subtitle) = build(mtm, &card, &target);
        panel.orderFrontRegardless();
        replace(Some(Shown { number, panel, subtitle, _target: target }));
    });
    number
}

pub fn hide(app: &AppHandle) {
    SHOWN_NUMBER.store(0, Ordering::SeqCst);
    let _ = app.run_on_main_thread(|| {
        if SHOWN_NUMBER.load(Ordering::SeqCst) == 0 {
            replace(None);
        }
    });
}

/// Changes the second line of a card, as long as it is shown.
pub fn tell(app: &AppHandle, number: u64, text: String) {
    let _ = app.run_on_main_thread(move || {
        SHOWN.with_borrow(|shown| {
            if let Some(shown) = shown.as_ref().filter(|shown| shown.number == number) {
                shown.subtitle.setStringValue(&NSString::from_str(&text));
            }
        })
    });
}

/// Hide the card unless another one has replaced it.
pub fn hide_if_shown(app: &AppHandle, number: u64) -> bool {
    if SHOWN_NUMBER.compare_exchange(number, 0, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return false;
    }
    let _ = app.run_on_main_thread(move || {
        if SHOWN.with_borrow(|shown| shown.as_ref().is_some_and(|shown| shown.number == number)) {
            replace(None);
        }
    });
    true
}

fn replace(card: Option<Shown>) {
    if let Some(old) = SHOWN.replace(card) {
        old.panel.orderOut(None);
    }
}

fn label(mtm: MainThreadMarker, text: &str, font: &NSFont, color: &NSColor) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    label.setFont(Some(font));
    label.setTextColor(Some(color));
    label.setSelectable(false);
    label
}

fn stack(mtm: MainThreadMarker, views: &[&NSView], orientation: NSUserInterfaceLayoutOrientation, spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
    stack.setOrientation(orientation);
    stack.setSpacing(spacing);
    stack
}

fn app_icon(id: &str) -> Option<Retained<NSImage>> {
    let id = if id == "com.apple.WebKit" { "com.apple.Safari" } else { id };
    let workspace = NSWorkspace::sharedWorkspace();
    let path = workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?.path()?;
    Some(workspace.iconForFile(&path))
}

fn build(mtm: MainThreadMarker, card: &Card, target: &ClickTarget) -> (Retained<NSPanel>, Retained<NSTextField>) {
    let (horizontal, vertical) =
        (NSUserInterfaceLayoutOrientation::Horizontal, NSUserInterfaceLayoutOrientation::Vertical);

    let (title, subtitle) = card.texts();
    let title = label(mtm, &title, &NSFont::boldSystemFontOfSize(13.0), &NSColor::labelColor());
    let subtitle = label(mtm, &subtitle, &NSFont::systemFontOfSize(12.0), &NSColor::secondaryLabelColor());
    let texts = stack(mtm, &[&title, &subtitle], vertical, 2.0);
    texts.setAlignment(NSLayoutAttribute::Leading);

    let heading = match app_icon(&card.call().id) {
        Some(icon) => {
            let icon = NSImageView::imageViewWithImage(&icon, mtm);
            icon.widthAnchor().constraintEqualToConstant(36.0).setActive(true);
            icon.heightAnchor().constraintEqualToConstant(36.0).setActive(true);
            stack(mtm, &[&icon, &texts], horizontal, 10.0)
        }
        None => stack(mtm, &[&texts], horizontal, 10.0),
    };

    let content = stack(mtm, &[&heading], vertical, 12.0);
    content.setAlignment(NSLayoutAttribute::Leading);
    content.setEdgeInsets(NSEdgeInsets { top: 14.0, left: 14.0, bottom: 14.0, right: 14.0 });

    let buttons = card.buttons();
    if !buttons.is_empty() {
        let row = stack(mtm, &[], horizontal, 8.0);
        for (i, (title, answer)) in buttons.iter().enumerate() {
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(&NSString::from_str(title), Some(target), Some(sel!(clicked:)), mtm)
            };
            button.setTag(ANSWERS.iter().position(|known| known == answer).unwrap_or_default() as isize);
            if *answer == Answer::Never {
                button.setBordered(false);
                button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
            }
            if i + 1 == buttons.len() {
                emphasize(&button);
            }
            // The rarely needed button stays apart on the left.
            let gravity = if *answer == Answer::Never { NSStackViewGravity::Leading } else { NSStackViewGravity::Trailing };
            row.addView_inGravity(&button, gravity);
        }
        content.addArrangedSubview(&row);
        row.widthAnchor().constraintEqualToConstant(WIDTH - 28.0).setActive(true);
    }
    content.widthAnchor().constraintEqualToConstant(WIDTH).setActive(true);

    let size = NSSize::new(WIDTH, content.fittingSize().height);
    let background = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), NSRect::new(NSPoint::ZERO, size));
    background.setMaterial(NSVisualEffectMaterial::Popover);
    background.setState(NSVisualEffectState::Active);
    background.setWantsLayer(true);
    unsafe {
        let layer: *mut AnyObject = msg_send![&*background, layer];
        let _: () = msg_send![layer, setCornerRadius: 14.0f64];
        let _: () = msg_send![layer, setMasksToBounds: true];
    }
    content.setTranslatesAutoresizingMaskIntoConstraints(true);
    content.setFrame(NSRect::new(NSPoint::ZERO, size));
    background.addSubview(&content);

    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        NSRect::new(top_right(mtm, size), size),
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setTitle(&NSString::from_str("Meetily call"));
    panel.setLevel(NSStatusWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setHidesOnDeactivate(false);
    // Closing the main window hides the app; the card must stay.
    panel.setCanHide(false);
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    panel.setMovableByWindowBackground(true);
    panel.setContentView(Some(&background));
    (panel, subtitle)
}

/// Color the suggested button. A standard one would stay gray, because the panel is never active.
fn emphasize(button: &NSButton) {
    let size = button.fittingSize();
    button.setBordered(false);
    button.setContentTintColor(Some(&NSColor::whiteColor()));
    button.setWantsLayer(true);
    unsafe {
        let layer: *mut AnyObject = msg_send![button, layer];
        let color: *mut AnyObject = msg_send![&*NSColor::controlAccentColor(), CGColor];
        let _: () = msg_send![layer, setBackgroundColor: color];
        let _: () = msg_send![layer, setCornerRadius: 6.0f64];
    }
    button.widthAnchor().constraintEqualToConstant(size.width).setActive(true);
    button.heightAnchor().constraintEqualToConstant(size.height).setActive(true);
}

/// Corner of the screen with the pointer: that is where the user is.
fn top_right(mtm: MainThreadMarker, size: NSSize) -> NSPoint {
    let pointer = NSEvent::mouseLocation();
    let contains = |frame: NSRect| {
        pointer.x >= frame.origin.x
            && pointer.x < frame.origin.x + frame.size.width
            && pointer.y >= frame.origin.y
            && pointer.y <= frame.origin.y + frame.size.height
    };
    let screen = NSScreen::screens(mtm).iter().find(|screen| contains(screen.frame())).or_else(|| NSScreen::mainScreen(mtm));
    let Some(area) = screen.map(|screen| screen.visibleFrame()) else { return NSPoint::ZERO };
    NSPoint::new(
        area.origin.x + area.size.width - size.width - MARGIN,
        area.origin.y + area.size.height - size.height - MARGIN,
    )
}

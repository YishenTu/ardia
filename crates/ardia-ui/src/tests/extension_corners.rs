use std::time::Duration;

use ardia_engine::NativeViewHandle;
use ardia_state::settings::SettingsPatch;
use ardia_state::{Action, TabId};
use ardia_theme::layout::panel;
use gpui::{
    AppContext as _, Bounds, Corners, Hsla, NativeViewId, Pixels, Rgba, ScaledPixels,
    TestAppContext, point, px,
};

use super::support::Browser;
use crate::host_data::{ExtensionPopupView, SidePanelView};
use crate::sidebar::motion_clock;

fn handle_of(raw: usize) -> NativeViewHandle {
    NativeViewHandle(raw as *mut std::ffi::c_void)
}

fn settle(browser: &Browser, cx: &mut TestAppContext) {
    for _ in 0..4 {
        motion_clock::advance(Duration::from_millis(400));
        cx.executor().advance_clock(Duration::from_millis(400));
        browser.redraw(cx);
    }
}

fn popup(size: (f32, f32)) -> ExtensionPopupView {
    ExtensionPopupView {
        extension_id: "a".into(),
        name: "Alpha".into(),
        view: Some(handle_of(0x5000)),
        size,
        sized: true,
    }
}

fn hosted(browser: &Browser, cx: &mut TestAppContext, slot: &str) -> NativeViewId {
    let slot = TabId::new(slot);
    let owner = browser.handle.window_id();
    browser
        .handle
        .read_with(cx, |view, cx| {
            view.popup_natives
                .view_of(&slot, owner, cx)
                .map(|native| native.id())
        })
        .expect("open")
        .expect("the extension view is attached")
}

fn reaches(
    browser: &Browser,
    cx: &mut TestAppContext,
    at: gpui::Point<Pixels>,
) -> Option<NativeViewId> {
    cx.hit_test_native_view(browser.handle.into(), at)
}

fn assert_clipped_to(
    browser: &Browser,
    cx: &mut TestAppContext,
    slot: &str,
    body: Bounds<Pixels>,
    corners: Corners<Pixels>,
    case: &str,
) {
    let view = hosted(browser, cx, slot);
    assert_eq!(
        reaches(browser, cx, body.center()),
        Some(view),
        "{case}: the view still takes input in its middle"
    );
    let slot = TabId::new(slot);
    assert_eq!(
        browser
            .handle
            .read_with(cx, |view, cx| view.popup_natives.corners(&slot, cx))
            .expect("open"),
        Some(corners),
        "{case}: the platform clips the view to the card's corners"
    );
    let (rounds_visible_clip, hole, scale) = painted_hole(browser, cx, view);
    assert!(
        rounds_visible_clip,
        "{case}: GPUI rounds the hole it cuts for the view"
    );
    assert_eq!(
        hole,
        corners.scale(scale),
        "{case}: the hole GPUI cuts follows the card's corners"
    );
}

fn painted_hole(
    browser: &Browser,
    cx: &mut TestAppContext,
    view: NativeViewId,
) -> (bool, Corners<ScaledPixels>, f32) {
    cx.update_window(browser.handle.into(), |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        let painted = window
            .rendered_scene()
            .attached_native_views()
            .find(|painted| painted.id == view)
            .map(|painted| (painted.round_visible_clip, painted.hole_corner_radii))
            .expect("the extension view is painted");
        (painted.0, painted.1, window.scale_factor())
    })
    .expect("open")
}

fn popup_body(browser: &Browser, cx: &mut TestAppContext) -> Bounds<Pixels> {
    let card = browser
        .bounds(cx, "extension-popup")
        .expect("the popup shows");
    let border = px(0.5);
    Bounds::from_corners(
        point(card.left() + border, card.top() + border),
        point(card.right() - border, card.bottom() - border),
    )
}

#[gpui::test]
fn an_extension_popup_clips_its_page_to_the_card_corners_as_it_resizes(cx: &mut TestAppContext) {
    motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    let corners = Corners::all(crate::scale::px(panel::RADIUS));
    for size in [(320.0, 480.0), (520.0, 220.0), (180.0, 600.0)] {
        browser
            .host
            .set_extension_popup(browser.window.clone(), Some(popup(size)));
        settle(&browser, cx);
        let body = popup_body(&browser, cx);
        assert_clipped_to(
            &browser,
            cx,
            "extension-popup",
            body,
            corners,
            &format!("popup {size:?}"),
        );
    }
    motion_clock::run_freely();
}

#[gpui::test]
fn an_extension_side_panel_clips_its_page_to_the_card_bottom_corners(cx: &mut TestAppContext) {
    motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    browser.host.set_side_panel(
        browser.window.clone(),
        Some(SidePanelView {
            extension_id: "a".into(),
            title: "Alpha".into(),
            icon: None,
            view: Some(handle_of(0x6000)),
        }),
    );
    settle(&browser, cx);
    let radius = browser
        .handle
        .read_with(cx, |view, _| {
            view.chrome_layout().expect("laid out").frame.radius
        })
        .expect("open");
    assert!(radius > 2.0, "the default page frame rounds its card");
    let card = browser
        .bounds(cx, "extension-side-panel")
        .expect("the side panel shows");
    let header = px(crate::popovers::side_panel::HEADER + 0.5);
    let body = Bounds::from_corners(
        point(card.left(), card.top() + header),
        point(card.right(), card.bottom()),
    );
    let corners = Corners {
        bottom_right: crate::scale::px(radius),
        bottom_left: crate::scale::px(radius),
        ..Default::default()
    };
    assert_clipped_to(
        &browser,
        cx,
        "extension-side-panel",
        body,
        corners,
        "side panel",
    );
    motion_clock::run_freely();
}

fn same_colour_whatever_the_fade(painted: Hsla, wanted: Hsla) -> bool {
    let (painted, wanted) = (Rgba::from(painted), Rgba::from(wanted));
    [
        (painted.r, wanted.r),
        (painted.g, wanted.g),
        (painted.b, wanted.b),
    ]
    .iter()
    .all(|(a, b)| (a - b).abs() < 0.01)
}

fn side_panel_body_fill(browser: &Browser, cx: &mut TestAppContext) -> Option<Hsla> {
    let card = browser.bounds(cx, "extension-side-panel")?;
    let header = px(crate::popovers::side_panel::HEADER + 0.5);
    let top = card.top() + header;
    cx.update_window(browser.handle.into(), |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        let scale = window.scale_factor();
        let near = |a: ScaledPixels, b: Pixels| (a.0 / scale - f32::from(b)).abs() <= 1.0;
        window
            .painted_quads()
            .iter()
            .filter(|quad| {
                near(quad.bounds.origin.x, card.left())
                    && near(quad.bounds.origin.y, top)
                    && near(quad.bounds.size.width, card.size.width)
                    && near(quad.bounds.size.height, card.bottom() - top)
            })
            .find_map(|quad| quad.background.as_solid())
    })
    .expect("open")
}

fn set_appearance(browser: &Browser, cx: &mut TestAppContext, appearance: &str) -> Hsla {
    browser.act(
        cx,
        Action::UpdateSettings {
            patch: SettingsPatch::new().set("appearance", appearance),
            from_sync: false,
        },
    );
    settle(browser, cx);
    browser.view(cx, |view| view.look.p.card)
}

fn open_side_panel(browser: &Browser, raw: usize) {
    browser.host.set_side_panel(
        browser.window.clone(),
        Some(SidePanelView {
            extension_id: "a".into(),
            title: "Alpha".into(),
            icon: None,
            view: Some(handle_of(raw)),
        }),
    );
}

fn side_panel_page_background(browser: &Browser, cx: &mut TestAppContext) -> Hsla {
    let page = hosted(browser, cx, "extension-side-panel");
    cx.update_window(browser.handle.into(), |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        window
            .rendered_scene()
            .attached_native_views()
            .find(|painted| painted.id == page)
            .map(|painted| painted.background)
    })
    .expect("open")
    .expect("the panel's page is painted")
}

#[gpui::test]
fn a_dark_side_panel_never_shows_white_behind_its_page_as_it_slides(cx: &mut TestAppContext) {
    motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    let card = set_appearance(&browser, cx, "dark");
    assert!(
        !same_colour_whatever_the_fade(card, gpui::white()),
        "the dark palette's card isn't white"
    );
    open_side_panel(&browser, 0x7000);
    browser.redraw(cx);
    motion_clock::advance(Duration::from_millis(75));
    cx.executor().advance_clock(Duration::from_millis(75));
    browser.redraw(cx);
    let sliding = side_panel_body_fill(&browser, cx).expect("the body paints while it slides");
    assert!(
        same_colour_whatever_the_fade(sliding, card),
        "while the panel slides in, the body behind its page is the card colour, not {sliding:?}"
    );
    settle(&browser, cx);
    let behind_page = side_panel_page_background(&browser, cx);
    assert_eq!(
        behind_page, card,
        "the colour shown where the page lags is the card colour"
    );
    motion_clock::run_freely();
}

#[gpui::test]
fn an_open_side_panel_follows_the_appearance_behind_its_page(cx: &mut TestAppContext) {
    motion_clock::step_by_hand();
    let browser = Browser::open(cx);
    let dark = set_appearance(&browser, cx, "dark");
    open_side_panel(&browser, 0x8000);
    settle(&browser, cx);
    let light = set_appearance(&browser, cx, "light");
    assert!(
        !same_colour_whatever_the_fade(light, dark),
        "the light and dark cards differ"
    );
    let behind_page = side_panel_page_background(&browser, cx);
    assert_eq!(
        behind_page, light,
        "after switching to light with the panel open, the colour where its page lags is the light card"
    );
    motion_clock::run_freely();
}

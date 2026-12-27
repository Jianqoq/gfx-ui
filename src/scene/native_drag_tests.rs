use super::scene::Scene;

#[test]
fn native_window_drag_is_a_cancelable_one_shot_request() {
    let mut scene = Scene::default();
    scene.request_native_window_drag();
    scene.request_native_window_drag();
    assert!(scene.take_native_window_drag_request());
    assert!(!scene.take_native_window_drag_request());
    scene.request_native_window_drag();
    scene.cancel_native_window_drag_request();
    assert!(!scene.take_native_window_drag_request());
}

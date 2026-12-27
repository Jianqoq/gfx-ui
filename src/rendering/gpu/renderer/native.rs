use super::*;
impl FrameRenderer {
    pub fn render(
        &mut self,
        scene: Scene<'_>,
        fonts: &mut backend::TextFontSystem,
        text: &mut backend::TextContext,
        target: Target<'_>,
    ) -> anyhow::Result<Submission> {
        let renderer = &mut self.backend;
        match target {
            Target::Capture(texture) => {
                let submission = match scene {
                    Scene::Immediate(scene) => renderer
                        .render_with_text_to_texture(scene, fonts, text, texture)
                        .map_err(super::super::native_error)?,
                    Scene::Retained(scene) => renderer
                        .render_retained_with_text_to_target(scene, fonts, text, texture.into())
                        .map_err(super::super::native_error)?,
                };
                Ok(Submission::Capture(submission))
            }
            Target::Window(target) => {
                let submission = match scene {
                    Scene::Immediate(scene) => renderer
                        .render_with_text_to_target_use(scene, fonts, text, target)
                        .map_err(super::super::native_error)?,
                    Scene::Retained(scene) => renderer
                        .render_retained_with_text_to_target_use(scene, fonts, text, target)
                        .map_err(super::super::native_error)?,
                };
                Ok(Submission::Window(submission))
            }
        }
    }
}

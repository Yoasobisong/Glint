//! Small single-choice settings use the same inset segmented plate as Theme.
//! Installed fonts, devices, user-named profiles and multi-select menus stay dropdowns.
use super::*;

pub(super) struct Options {
    pub items: Vec<(String, SettingAction)>,
    pub active: usize,
}
impl Options {
    pub fn fixed(items: &[(&str, SettingAction)], active: usize, locale: &str) -> Self {
        Self {
            items: items
                .iter()
                .map(|(s, a)| (glint_core::locale::label(s, locale).into_owned(), *a))
                .collect(),
            active,
        }
    }
    pub fn choice(id: ChoiceId, cfg: &GlintConfig, ui: &basics::UiState) -> Option<Self> {
        let (items, active) = match id {
            ChoiceId::Basic(id) => {
                if matches!(
                    id,
                    basics::Choice::Font
                        | basics::Choice::DisplayProfile(_)
                        | basics::Choice::ProfileRuleProfile(_)
                        | basics::Choice::RuleDisplay(..)
                        | basics::Choice::ProfileActions(_)
                        | basics::Choice::AppPicker(_)
                ) {
                    return None;
                }
                let items = basics::choice_options(id, cfg, ui);
                let active = basics::chosen_choice_index(id, cfg, ui);
                let items = items
                    .into_iter()
                    .enumerate()
                    .map(|(i, (s, a))| {
                        let label = if basics::choice_is_literal(id, cfg, ui, i) {
                            s
                        } else {
                            glint_core::locale::label(&s, &cfg.language).into_owned()
                        };
                        (label, a)
                    })
                    .collect();
                (items, active)
            }
            ChoiceId::Monitor(id) => {
                if matches!(id, monitor::Choice::Gpu | monitor::Choice::CompactDrives) {
                    return None;
                }
                let items = monitor::choices(id, cfg, ui)
                    .into_iter()
                    .map(|(s, a)| (glint_core::locale::label(&s, &cfg.language).into_owned(), a))
                    .collect();
                (items, monitor::chosen_choice_index(id, cfg, ui))
            }
            ChoiceId::Music(id) if matches!(id,music::Choice::Text|music::Choice::Pause|music::Choice::Layout)=>{
                let items=music::choices(id,cfg,ui).into_iter().map(|(label,a)|(glint_core::locale::label(&label,&cfg.language).into_owned(),a)).collect();
                (items,music::chosen_choice_index(id,cfg,ui))
            },
            _ => return None,
        };
        let options = Self { items, active };
        (2..=4).contains(&options.items.len()).then_some(options)
    }
}

#[derive(Debug)]
pub(super) struct Layout {
    pub width: f32,
    pub cells: Vec<f32>,
}
pub(super) fn layout(text_widths: &[f32], available: f32, fixed: bool) -> Option<Layout> {
    let n = text_widths.len();
    if n == 0 || (!fixed && !(2..=4).contains(&n)) || available < 8.0 {
        return None;
    }
    let widths: Vec<_> = text_widths.iter().map(|w| w.max(0.0) + 24.0).collect();
    let needed = widths.iter().sum::<f32>() + 4.0;
    if needed > available && !fixed {
        return None;
    }
    let uniform = widths.iter().copied().fold(0.0, f32::max) * n as f32 + 4.0;
    let width = if uniform <= available {
        uniform
    } else {
        needed
    }
    .max(160.0)
    .min(available);
    let cells = if uniform <= width {
        vec![(width - 4.0) / n as f32; n]
    } else {
        let body = width - 4.0;
        let sum = needed - 4.0;
        if body >= sum {
            widths
                .into_iter()
                .map(|w| w + (body - sum) / n as f32)
                .collect()
        } else {
            // Only pre-existing fixed controls use this small-window fallback.
            widths.into_iter().map(|w| w * body / sum).collect()
        }
    };
    Some(Layout { width, cells })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint(
    cv: &Canvas<'_>,
    fonts: &SettingsFonts,
    options: &Options,
    layout: &Layout,
    r: RectF,
    hovered: Option<(f32, f32)>,
    alpha: f32,
    hits: &mut Vec<HitZone>,
) {
    cv.fill_rr(r.x, r.y, r.w, r.h, 7.0, cv.color(COL_SEG_BG, alpha));
    cv.stroke_rr(
        r.x + 0.5,
        r.y + 0.5,
        r.w - 1.0,
        r.h - 1.0,
        6.5,
        0.8,
        cv.color(COL_DIVIDER, 0.9 * alpha),
    );
    let mut x = r.x + 2.0;
    for (i, ((label, action), width)) in options.items.iter().zip(&layout.cells).enumerate() {
        let cell = RectF::new(x, r.y + 2.0, *width, r.h - 4.0);
        let on = i == options.active;
        let over = alpha >= 1.0 && hovered.is_some_and(|(x, y)| cell.contains(x, y));
        if on || over {
            cv.fill_rr(
                cell.x,
                cell.y,
                cell.w,
                cell.h,
                5.5,
                cv.color(if on { COL_SEG_ON } else { COL_HOVER }, alpha),
            );
        }
        cv.text_raw(
            &fonts.small_center,
            label,
            cell.x,
            cell.y,
            cell.w,
            cell.h,
            cv.color(if on { COL_INK1 } else { COL_INK2 }, alpha),
        );
        hits.push(HitZone {
            rect: cell,
            action: *action,
            in_sidebar: false,
        });
        x += width;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_is_literal_and_current_selection_is_kept() {
        let mut cfg = GlintConfig::default();
        let ui = basics::UiState::default();
        let id = ChoiceId::Basic(basics::Choice::Language);
        let choices = Options::choice(id, &cfg, &ui).unwrap();
        assert_eq!(choices.active, 0);
        assert_eq!(choices.items[0].0, "简体中文");
        assert_eq!(choices.items[1].0, "English");
        assert!(
            choices.items[1].1
                == SettingAction::Basic(basics::Action::Choose(basics::Choice::Language, 1))
        );
        cfg.language = "en-US".into();
        let choices = Options::choice(id, &cfg, &ui).unwrap();
        assert_eq!(choices.active, 1);
        assert_eq!(choices.items[0].0, "简体中文");
    }
    #[test]
    fn monitor_and_window_rules_have_direct_actions_not_popup_actions() {
        let mut cfg = GlintConfig::default();
        cfg.monitor_options.interval_seconds = 2;
        cfg.on_maximized = 2;
        let ui = basics::UiState::default();
        let choices =
            Options::choice(ChoiceId::Monitor(monitor::Choice::Interval), &cfg, &ui).unwrap();
        assert_eq!(choices.active, 1);
        assert!(
            choices.items[0].1 == SettingAction::SetMonitorChoice(monitor::Choice::Interval, 0)
        );
        let choices =
            Options::choice(ChoiceId::Basic(basics::Choice::Maximized), &cfg, &ui).unwrap();
        assert_eq!(choices.active, 2);
        assert!(
            choices.items[0].1
                == SettingAction::Basic(basics::Action::Choose(basics::Choice::Maximized, 0))
        );
    }
    #[test]
    fn fonts_hardware_profiles_and_multiselect_keep_their_dropdowns() {
        let cfg = GlintConfig::default();
        let ui = basics::UiState::default();
        for id in [
            ChoiceId::Basic(basics::Choice::Font),
            ChoiceId::Basic(basics::Choice::DisplayProfile(0)),
            ChoiceId::Basic(basics::Choice::ClockColor),
            ChoiceId::Basic(basics::Choice::DayBegin),
            ChoiceId::Monitor(monitor::Choice::Gpu),
            ChoiceId::Monitor(monitor::Choice::CompactDrives),
            ChoiceId::OpenPage,
            ChoiceId::KeepAwake,
        ] {
            assert!(Options::choice(id, &cfg, &ui).is_none());
        }
    }
    #[test]
    fn short_segment_cells_fit_text_and_long_or_many_options_fall_back() {
        let l = layout(&[52.0, 30.0, 30.0], 320.0, false).unwrap();
        assert!((l.cells.iter().sum::<f32>() + 4.0 - l.width).abs() < 0.001);
        assert!(l.cells[0] >= 76.0);
        let l = layout(&[140.0, 40.0, 40.0], 320.0, false).unwrap();
        assert!(l.cells[0] >= 164.0 && l.width <= 320.0);
        assert!(layout(&[180.0; 3], 320.0, false).is_none());
        assert!(layout(&[20.0; 5], 320.0, false).is_none());
        assert!(layout(&[], 320.0, true).is_none());
    }
}

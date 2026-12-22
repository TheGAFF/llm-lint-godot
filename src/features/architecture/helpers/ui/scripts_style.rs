use super::{
    checks::ObservedStyleBox,
    eval_colors::{ColorTable, eval_vec2_expr},
    oklch::Rgba,
};
use crate::features::architecture::helpers::accessibility::eval::{ConstTable, LocalValue, text};
use std::collections::BTreeMap;
use tree_sitter::Node;

#[derive(Clone, Debug)]
pub(in crate::features::architecture::helpers) struct StyleBoxBuilder {
    pub style: ObservedStyleBox,
    pub is_button_style: bool,
}

impl StyleBoxBuilder {
    pub(in crate::features::architecture::helpers) fn new(
        class_name: String,
        line: usize,
        column: usize,
        is_button_style: bool,
    ) -> Self {
        let is_empty = class_name == "StyleBoxEmpty";
        Self {
            style: ObservedStyleBox {
                class_name,
                line,
                column,
                is_empty,
                ..ObservedStyleBox::default()
            },
            is_button_style,
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "StyleBox property applier forwards lookup tables and local scopes without cloning"
    )]
    pub(in crate::features::architecture::helpers) fn apply_property(
        &mut self,
        prop: &str,
        right: Node<'_>,
        line: usize,
        col: usize,
        file: &str,
        source: &str,
        consts: &ConstTable,
        colors: &ColorTable,
        scalar_locals: &BTreeMap<String, LocalValue>,
        color_locals: &BTreeMap<String, Rgba>,
    ) {
        match prop {
            "draw_center" => {
                self.style.draw_center = match text(right, source).trim() {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                };
            }
            "bg_color" | "color" => {
                if let Some(rgba) = colors.eval_single_color(
                    file,
                    right,
                    source,
                    consts,
                    scalar_locals,
                    color_locals,
                ) {
                    self.style.bg_color = Some((rgba, line, col));
                }
            }
            "border_color" | "rim_color" => {
                if let Some(rgba) = colors.eval_single_color(
                    file,
                    right,
                    source,
                    consts,
                    scalar_locals,
                    color_locals,
                ) {
                    self.style.border_color = Some((rgba, line, col));
                }
            }
            "border_width_left" => {
                self.style.border_widths[0] =
                    consts.eval_scalar(file, right, source, scalar_locals);
            }
            "border_width_right" => {
                self.style.border_widths[1] =
                    consts.eval_scalar(file, right, source, scalar_locals);
            }
            "border_width_top" => {
                self.style.border_widths[2] =
                    consts.eval_scalar(file, right, source, scalar_locals);
            }
            "border_width_bottom" => {
                self.style.border_widths[3] =
                    consts.eval_scalar(file, right, source, scalar_locals);
            }
            "corner_radius_top_left" => {
                self.style.corner_radii[0] = consts.eval_scalar(file, right, source, scalar_locals);
            }
            "corner_radius_top_right" => {
                self.style.corner_radii[1] = consts.eval_scalar(file, right, source, scalar_locals);
            }
            "corner_radius_bottom_left" => {
                self.style.corner_radii[2] = consts.eval_scalar(file, right, source, scalar_locals);
            }
            "corner_radius_bottom_right" => {
                self.style.corner_radii[3] = consts.eval_scalar(file, right, source, scalar_locals);
            }
            "corner_detail" => {
                self.style.corner_detail = consts.eval_scalar(file, right, source, scalar_locals);
            }
            _ => self.apply_margin_or_extra_property(
                prop,
                right,
                file,
                source,
                consts,
                scalar_locals,
            ),
        }
    }

    fn apply_margin_or_extra_property(
        &mut self,
        prop: &str,
        right: Node<'_>,
        file: &str,
        source: &str,
        consts: &ConstTable,
        scalar_locals: &BTreeMap<String, LocalValue>,
    ) {
        match prop {
            "content_margin_left" => {
                self.style.content_margins[0] =
                    consts.eval_scalar(file, right, source, scalar_locals);
            }
            "content_margin_right" => {
                self.style.content_margins[1] =
                    consts.eval_scalar(file, right, source, scalar_locals);
            }
            "content_margin_top" => {
                self.style.content_margins[2] =
                    consts.eval_scalar(file, right, source, scalar_locals);
            }
            "content_margin_bottom" => {
                self.style.content_margins[3] =
                    consts.eval_scalar(file, right, source, scalar_locals);
            }
            "expand_margin_left" => {
                self.style.expand_margins[0] =
                    consts.eval_scalar(file, right, source, scalar_locals);
            }
            "expand_margin_right" => {
                self.style.expand_margins[1] =
                    consts.eval_scalar(file, right, source, scalar_locals);
            }
            "expand_margin_top" => {
                self.style.expand_margins[2] =
                    consts.eval_scalar(file, right, source, scalar_locals);
            }
            "expand_margin_bottom" => {
                self.style.expand_margins[3] =
                    consts.eval_scalar(file, right, source, scalar_locals);
            }
            "shadow_size" => {
                self.style.shadow_size = consts.eval_scalar(file, right, source, scalar_locals);
            }
            "shadow_offset" => {
                self.style.shadow_offset =
                    eval_vec2_expr(file, right, source, consts, scalar_locals);
            }
            "thickness" => {
                self.style.thickness = consts.eval_scalar(file, right, source, scalar_locals);
            }
            "vertical" => {
                self.style.vertical = match text(right, source).trim() {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                };
            }
            _ => {}
        }
    }

    pub(in crate::features::architecture::helpers) fn apply_method(
        &mut self,
        method: &str,
        args: &[Node<'_>],
        file: &str,
        source: &str,
        consts: &ConstTable,
        scalar_locals: &BTreeMap<String, LocalValue>,
    ) {
        match method {
            "set_border_width_all" if args.len() == 1 => {
                if let Some(val) = consts.eval_scalar(file, args[0], source, scalar_locals) {
                    self.style.border_widths = [Some(val); 4];
                }
            }
            "set_corner_radius_all" if args.len() == 1 => {
                if let Some(val) = consts.eval_scalar(file, args[0], source, scalar_locals) {
                    self.style.corner_radii = [Some(val); 4];
                }
            }
            "set_content_margin_all" if args.len() == 1 => {
                if let Some(val) = consts.eval_scalar(file, args[0], source, scalar_locals) {
                    self.style.content_margins = [Some(val); 4];
                }
            }
            "set_expand_margin_all" if args.len() == 1 => {
                if let Some(val) = consts.eval_scalar(file, args[0], source, scalar_locals) {
                    self.style.expand_margins = [Some(val); 4];
                }
            }
            "set_border_width" if args.len() == 2 => {
                if let (Some(idx), Some(val)) = (
                    side_index(text(args[0], source)),
                    consts.eval_scalar(file, args[1], source, scalar_locals),
                ) {
                    self.style.border_widths[idx] = Some(val);
                }
            }
            "set_content_margin" if args.len() == 2 => {
                if let (Some(idx), Some(val)) = (
                    side_index(text(args[0], source)),
                    consts.eval_scalar(file, args[1], source, scalar_locals),
                ) {
                    self.style.content_margins[idx] = Some(val);
                }
            }
            "set_expand_margin" if args.len() == 2 => {
                if let (Some(idx), Some(val)) = (
                    side_index(text(args[0], source)),
                    consts.eval_scalar(file, args[1], source, scalar_locals),
                ) {
                    self.style.expand_margins[idx] = Some(val);
                }
            }
            _ => {}
        }
    }
}

fn side_index(raw: &str) -> Option<usize> {
    match raw.trim() {
        "SIDE_LEFT" | "0" => Some(0),
        "SIDE_TOP" | "1" => Some(2),
        "SIDE_RIGHT" | "2" => Some(1),
        "SIDE_BOTTOM" | "3" => Some(3),
        _ => None,
    }
}

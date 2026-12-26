//! Which outputs make the frame, and their numbers (P3 specifications §9). No
//! Windows code, so that it is tested on Linux.

use utsushi_ipc::control::MAX_OUTPUTS;
use utsushi_os::helper::input::Place;
use utsushi_os::helper::outputs::{Arrangement, arrange};

/// An output that enumeration found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// `\\.\DISPLAY1`: how the output is found again.
    pub name: String,
    pub place: Place,
}

impl Output {
    /// The top left corner of the primary output is the origin of the virtual
    /// desktop.
    fn is_primary(&self) -> bool {
        (self.place.left, self.place.top) == (0, 0)
    }
}

/// The outputs that make the frame.
pub struct Plan {
    /// An output's number is its index here: 0 is the primary output, then
    /// from left to right, then from top to bottom.
    pub outputs: Vec<Output>,
    /// The frame, with the places in the same order.
    pub arrangement: Arrangement,
    /// How many there would be, if only the primary output is shown because
    /// they are more than [`MAX_OUTPUTS`] or do not fit in one frame.
    pub too_many: Option<usize>,
}

impl Plan {
    /// The place of the frame on the virtual desktop.
    pub fn place(&self) -> Place {
        let (left, top) = self.arrangement.on_desktop(0, 0);
        let size = self.arrangement.size();
        Place {
            // It is the left edge of an output, so it is an `i32`.
            left: left as i32,
            top: top as i32,
            width: size.width,
            height: size.height,
        }
    }
}

/// Orders the outputs that are part of the desktop, in the order of the
/// enumeration, and arranges them. `None`: there is none to show.
pub fn plan(found: Vec<Output>) -> Option<Plan> {
    let mut outputs: Vec<Output> = Vec::new();
    for output in found {
        // Outputs that show the same are one: a click is on both.
        let new = outputs.iter().all(|o| o.place != output.place);
        if new && output.place.width > 0 && output.place.height > 0 {
            outputs.push(output);
        }
    }
    if !outputs.iter().any(Output::is_primary) {
        // Not expected: then the first of the enumeration leads.
        let rest = outputs.split_off(outputs.len().min(1));
        outputs.extend(sorted(rest));
    } else {
        outputs = sorted(outputs);
    }
    if outputs.len() <= MAX_OUTPUTS
        && let Some(arrangement) = arrange(&places(&outputs))
    {
        return Some(Plan {
            outputs,
            arrangement,
            too_many: None,
        });
    }
    let too_many = Some(outputs.len());
    outputs.truncate(1);
    let arrangement = arrange(&places(&outputs))?;
    Some(Plan {
        outputs,
        arrangement,
        too_many,
    })
}

fn sorted(mut outputs: Vec<Output>) -> Vec<Output> {
    outputs.sort_by_key(|o| (!o.is_primary(), o.place.left, o.place.top));
    outputs
}

fn places(outputs: &[Output]) -> Vec<Place> {
    outputs.iter().map(|o| o.place).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use utsushi_fb::rect::{FrameSize, Rect};

    fn output(name: &str, left: i32, top: i32, width: u32, height: u32) -> Output {
        Output {
            name: name.into(),
            place: Place {
                left,
                top,
                width,
                height,
            },
        }
    }

    fn names(plan: &Plan) -> Vec<&str> {
        plan.outputs.iter().map(|o| o.name.as_str()).collect()
    }

    #[test]
    fn the_primary_output_is_first_then_left_to_right_then_top_to_bottom() {
        let p = plan(vec![
            output("right", 100, 0, 50, 50),
            output("low", -80, 40, 80, 40),
            output("primary", 0, 0, 100, 60),
            output("high", -80, 0, 80, 40),
        ])
        .unwrap();
        assert_eq!(names(&p), ["primary", "high", "low", "right"]);
        assert_eq!(p.place(), output("", -80, 0, 230, 80).place);
        assert_eq!(p.arrangement.size(), FrameSize::new(230, 80));
        assert_eq!(p.arrangement.at()[0], Rect::new(80, 0, 100, 60));
        assert_eq!(p.arrangement.at()[2], Rect::new(0, 40, 80, 40));
        assert_eq!(p.too_many, None);
    }

    #[test]
    fn clones_and_empty_outputs_are_left_out() {
        let p = plan(vec![
            output("a", 0, 0, 100, 60),
            output("clone", 0, 0, 100, 60),
            output("empty", 100, 0, 0, 60),
        ])
        .unwrap();
        assert_eq!(names(&p), ["a"]);
        assert!(plan(vec![]).is_none());
        assert!(plan(vec![output("empty", 0, 0, 0, 60)]).is_none());
    }

    #[test]
    fn without_a_primary_output_the_first_one_leads() {
        let p = plan(vec![
            output("b", 50, 10, 10, 10),
            output("c", 30, 10, 10, 10),
            output("a", 10, 10, 10, 10),
        ])
        .unwrap();
        assert_eq!(names(&p), ["b", "a", "c"]);
    }

    /// 16 384 pixels fit, one more does not.
    #[test]
    fn a_box_that_does_not_fit_leaves_the_primary_output() {
        let wide = |second| {
            plan(vec![
                output("second", 8192, 0, second, 100),
                output("primary", 0, 0, 8192, 100),
            ])
            .unwrap()
        };
        assert_eq!(names(&wide(8192)), ["primary", "second"]);
        let p = wide(8193);
        assert_eq!(names(&p), ["primary"]);
        assert_eq!(p.too_many, Some(2));
        assert_eq!(p.arrangement.size(), FrameSize::new(8192, 100));
    }

    /// Without this, the service would end the helper for the message, again
    /// and again.
    #[test]
    fn more_outputs_than_the_message_holds_leave_the_primary_output() {
        let row = |n: i32| plan((0..n).map(|i| output("", i * 10, 0, 10, 10)).collect()).unwrap();
        assert_eq!(row(MAX_OUTPUTS as i32).outputs.len(), MAX_OUTPUTS);
        let p = row(MAX_OUTPUTS as i32 + 1);
        assert_eq!((p.outputs.len(), p.too_many), (1, Some(MAX_OUTPUTS + 1)));
        assert!(p.outputs[0].is_primary());
    }
}

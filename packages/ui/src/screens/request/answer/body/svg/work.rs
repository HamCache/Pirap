use resvg::tiny_skia::{Rect, Transform};
use resvg::usvg::filter::{Filter, Kind};
use resvg::usvg::{ClipPath, Group, Image, Mask, Node, Paint, Path, Stroke, Tree};

const MOST_WORK: f64 = 3e9;
const MOST_PIXELS_HELD: f64 = 64e6;
const EACH_NODE: f64 = 500.;
const MOST_DASHES: f64 = 1e6;
const A_DASH: f64 = 200.;
const LAYER_TO_CANVAS: f64 = 5.;

pub(super) fn is_affordable(tree: &Tree, scale: f32) -> bool {
    let canvas = Area {
        width: pixels(tree.size().width(), scale),
        height: pixels(tree.size().height(), scale),
    };
    let mut work = Work {
        left: MOST_WORK,
        largest_layer: Area {
            width: canvas.width * LAYER_TO_CANVAS,
            height: canvas.height * LAYER_TO_CANVAS,
        },
    };
    let on = Surface {
        at: Transform::from_scale(scale, scale),
        area: canvas,
        held: canvas.pixels(),
    };
    work.draw(tree.root(), on).is_some()
}

fn pixels(length: f32, scale: f32) -> f64 {
    f64::from(length) * f64::from(scale) + 1.
}

#[derive(Clone, Copy)]
struct Area {
    width: f64,
    height: f64,
}

impl Area {
    fn pixels(self) -> f64 {
        self.width * self.height
    }

    fn covered_by(self, place: Option<Rect>) -> Self {
        place.map_or(self, |place| Self {
            width: (f64::from(place.width()) + 4.).min(self.width),
            height: (f64::from(place.height()) + 4.).min(self.height),
        })
    }
}

#[derive(Clone, Copy)]
struct Surface {
    at: Transform,
    area: Area,
    held: f64,
}

impl Surface {
    fn moved(self, by: Transform) -> Self {
        Self {
            at: self.at.pre_concat(by),
            ..self
        }
    }
}

struct Work {
    left: f64,
    largest_layer: Area,
}

impl Work {
    fn spend(&mut self, pixels: f64) -> Option<()> {
        self.left -= pixels;
        (self.left >= 0.).then_some(())
    }

    fn hold(&mut self, on: Surface, pixels: f64) -> Option<Surface> {
        self.spend(pixels)?;
        let held = on.held + pixels;
        (held <= MOST_PIXELS_HELD).then_some(Surface { held, ..on })
    }

    fn draw(&mut self, group: &Group, on: Surface) -> Option<()> {
        for node in group.children() {
            self.spend(EACH_NODE)?;
            match node {
                Node::Group(inner) => self.group(inner, on)?,
                Node::Text(text) => self.group(text.flattened(), on)?,
                Node::Path(path) => self.path(path, on)?,
                Node::Image(image) => self.image(image, on)?,
            }
        }
        Some(())
    }

    fn image(&mut self, image: &Image, on: Surface) -> Option<()> {
        let size = image.size();
        self.hold(on, f64::from(size.width()) * f64::from(size.height()))?;
        let place = image.bounding_box().transform(on.at);
        self.spend(on.area.covered_by(place).pixels())
    }

    fn group(&mut self, group: &Group, on: Surface) -> Option<()> {
        let on = on.moved(group.transform());
        if !group.should_isolate() {
            return self.draw(group, on);
        }
        let place = group.layer_bounding_box().to_rect().transform(on.at);
        let area = self.largest_layer.covered_by(place);
        let on = self.hold(Surface { area, ..on }, area.pixels())?;
        self.draw(group, on)?;
        for filter in group.filters() {
            self.filter(filter, on)?;
        }
        self.clip(group.clip_path(), on)?;
        self.mask(group.mask(), on)
    }

    fn clip(&mut self, mut clip: Option<&ClipPath>, mut on: Surface) -> Option<()> {
        while let Some(shape) = clip {
            on = self.hold(on, on.area.pixels())?;
            self.draw(shape.root(), on.moved(shape.transform()))?;
            clip = shape.clip_path();
        }
        Some(())
    }

    fn mask(&mut self, mut mask: Option<&Mask>, mut on: Surface) -> Option<()> {
        while let Some(shape) = mask {
            on = self.hold(on, on.area.pixels())?;
            self.draw(shape.root(), on)?;
            mask = shape.mask();
        }
        Some(())
    }

    fn filter(&mut self, filter: &Filter, on: Surface) -> Option<()> {
        let (across, down) = on.at.get_scale();
        let steps = filter.primitives();
        let layer = on.area.pixels();
        let on = self.hold(on, layer * (steps.len() as f64 + 1.))?;
        for step in steps {
            let on_each_pixel = match step.kind() {
                Kind::Morphology(wide) => {
                    pixels(wide.radius_x().get() * 2., across)
                        * pixels(wide.radius_y().get() * 2., down)
                }
                Kind::ConvolveMatrix(matrix) => matrix.matrix().data().len() as f64 * 4.,
                Kind::Turbulence(noise) => f64::from(noise.num_octaves()) * 50.,
                Kind::Image(picture) => {
                    self.draw(picture.root(), on)?;
                    4.
                }
                _ => 20.,
            };
            self.spend(layer * on_each_pixel)?;
        }
        Some(())
    }

    fn path(&mut self, path: &Path, on: Surface) -> Option<()> {
        let place = path.stroke_bounding_box().transform(on.at);
        let place = on.area.covered_by(place);
        let outline = path.data().len() as f64 * place.height;
        if let Some(fill) = path.fill() {
            self.spend(place.pixels() + outline)?;
            self.paint(fill.paint(), on)?;
        }
        if let Some(stroke) = path.stroke() {
            self.spend(place.pixels() + outline * 2. + dashes(path, stroke) * A_DASH)?;
            self.paint(stroke.paint(), on)?;
        }
        Some(())
    }

    fn paint(&mut self, paint: &Paint, on: Surface) -> Option<()> {
        let Paint::Pattern(pattern) = paint else {
            return Some(());
        };
        let (across, down) = on.moved(pattern.transform()).at.get_scale();
        let area = Area {
            width: pixels(pattern.rect().width(), across),
            height: pixels(pattern.rect().height(), down),
        };
        let at = Transform::from_scale(across, down);
        let on = self.hold(Surface { at, area, ..on }, area.pixels())?;
        self.draw(pattern.root(), on)
    }
}

fn dashes(path: &Path, stroke: &Stroke) -> f64 {
    let Some(pattern) = stroke.dasharray() else {
        return 0.;
    };
    let place = path.bounding_box();
    let across = f64::from(place.width()).hypot(f64::from(place.height()));
    let period: f64 = pattern.iter().copied().map(f64::from).sum();
    (path.data().len() as f64 * across / period * pattern.len() as f64).min(MOST_DASHES)
}

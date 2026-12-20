// Vendored `iced_core` 2D primitives — the same shape and semantics as iced_core's
// Point/Size/Vector/Rectangle/Color/Radians/Transformation/Pixels/Padding/alignment/border,
// without the iced dependency. Shared by folia-render (iced app, via converting shims) and
// folia-visualizer-core (offscreen renderer, via re-export as its `core` types).

/// A 2D point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Point<T = f32> {
    /// The x coordinate.
    pub x: T,
    /// The y coordinate.
    pub y: T,
}

impl<T> Point<T> {
    /// Creates a new [`Point`] with the given coordinates.
    pub const fn new(x: T, y: T) -> Self {
        Self { x, y }
    }
}

impl Point {
    /// The origin (0, 0).
    pub const ORIGIN: Self = Self::new(0.0, 0.0);

    /// Computes the distance to another [`Point`].
    pub fn distance(&self, to: Point) -> f32 {
        let a = self.x - to.x;
        let b = self.y - to.y;

        a.hypot(b)
    }
}

impl<T> std::ops::Add<Vector<T>> for Point<T>
where
    T: std::ops::Add<Output = T>,
{
    type Output = Self;

    fn add(self, other: Vector<T>) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl<T> std::ops::AddAssign<Vector<T>> for Point<T>
where
    T: std::ops::AddAssign,
{
    fn add_assign(&mut self, other: Vector<T>) {
        self.x += other.x;
        self.y += other.y;
    }
}

impl<T> std::ops::Sub<Vector<T>> for Point<T>
where
    T: std::ops::Sub<Output = T>,
{
    type Output = Self;

    fn sub(self, other: Vector<T>) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl<T> std::ops::SubAssign<Vector<T>> for Point<T>
where
    T: std::ops::SubAssign,
{
    fn sub_assign(&mut self, other: Vector<T>) {
        self.x -= other.x;
        self.y -= other.y;
    }
}

impl From<[f32; 2]> for Point {
    fn from([x, y]: [f32; 2]) -> Self {
        Self { x, y }
    }
}

impl From<Point> for [f32; 2] {
    fn from(point: Point) -> [f32; 2] {
        [point.x, point.y]
    }
}

/// A 2D vector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vector<T = f32> {
    /// The X component of the [`Vector`]
    pub x: T,

    /// The Y component of the [`Vector`]
    pub y: T,
}

impl<T> Vector<T> {
    /// Creates a new [`Vector`] with the given components.
    pub const fn new(x: T, y: T) -> Self {
        Self { x, y }
    }
}

impl Vector {
    /// The zero [`Vector`].
    pub const ZERO: Self = Self::new(0.0, 0.0);
}

impl<T> std::ops::Neg for Vector<T>
where
    T: std::ops::Neg<Output = T>,
{
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

impl<T> std::ops::Add for Vector<T>
where
    T: std::ops::Add<Output = T>,
{
    type Output = Self;

    fn add(self, b: Self) -> Self {
        Self::new(self.x + b.x, self.y + b.y)
    }
}

impl<T> std::ops::AddAssign for Vector<T>
where
    T: std::ops::AddAssign,
{
    fn add_assign(&mut self, b: Self) {
        self.x += b.x;
        self.y += b.y;
    }
}

impl<T> std::ops::Sub for Vector<T>
where
    T: std::ops::Sub<Output = T>,
{
    type Output = Self;

    fn sub(self, b: Self) -> Self {
        Self::new(self.x - b.x, self.y - b.y)
    }
}

impl<T> std::ops::SubAssign for Vector<T>
where
    T: std::ops::SubAssign,
{
    fn sub_assign(&mut self, b: Self) {
        self.x -= b.x;
        self.y -= b.y;
    }
}

impl<T> std::ops::Mul<T> for Vector<T>
where
    T: std::ops::Mul<Output = T> + Copy,
{
    type Output = Self;

    fn mul(self, scale: T) -> Self {
        Self::new(self.x * scale, self.y * scale)
    }
}

impl<T> std::ops::MulAssign<T> for Vector<T>
where
    T: std::ops::MulAssign + Copy,
{
    fn mul_assign(&mut self, scale: T) {
        self.x *= scale;
        self.y *= scale;
    }
}

impl From<Vector> for [f32; 2] {
    fn from(vector: Vector) -> [f32; 2] {
        [vector.x, vector.y]
    }
}

impl From<[f32; 2]> for Vector {
    fn from([x, y]: [f32; 2]) -> Self {
        Self::new(x, y)
    }
}

impl From<Point> for Vector {
    fn from(point: Point) -> Self {
        Self::new(point.x, point.y)
    }
}

/// An amount of space in 2 dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Size<T = f32> {
    /// The width.
    pub width: T,
    /// The height.
    pub height: T,
}

impl<T> Size<T> {
    /// Creates a new [`Size`] with the given width and height.
    pub const fn new(width: T, height: T) -> Self {
        Self { width, height }
    }
}

impl<T> Size<T>
where
    T: std::cmp::PartialOrd + Default,
{
    /// Whether the width and height of the [`Size`] are not negative.
    pub fn is_empty(&self) -> bool {
        self.width < T::default() || self.height < T::default()
    }
}

impl Size {
    /// A [`Size`] with zero width and height.
    pub const ZERO: Size = Size::new(0.0, 0.0);

    /// A [`Size`] with a width of 1.0 unit.
    pub const UNIT_WIDTH: Size = Size::new(1.0, 0.0);

    /// A [`Size`] with a height of 1.0 unit.
    pub const UNIT_HEIGHT: Size = Size::new(0.0, 1.0);

    /// A [`Size`] with a width and height of 1.0 unit.
    pub const UNIT: Size = Size::new(1.0, 1.0);

    /// A [`Size`] with infinite width and height.
    pub const INFINITY: Size = Size::new(f32::INFINITY, f32::INFINITY);

    /// Increments the [`Size`] to account for the given padding.
    pub fn expand(self, top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Size::new(
            self.width + left + right,
            self.height + top + bottom,
        )
    }

    /// Rotates the [`Size`] and returns the minimum [`Size`]
    /// containing it.
    pub fn rotate(self, rotation: Radians) -> Size {
        if rotation == Radians(0.0) {
            return self;
        }

        let radians = f32::from(rotation);

        Size {
            width: (self.width * radians.cos()).abs()
                + (self.height * radians.sin()).abs(),
            height: (self.width * radians.sin()).abs()
                + (self.height * radians.cos()).abs(),
        }
    }
}

impl<T> std::ops::Add for Size<T>
where
    T: std::ops::Add<Output = T>,
{
    type Output = Self;

    fn add(self, b: Self) -> Self {
        Self::new(self.width + b.width, self.height + b.height)
    }
}

impl<T> std::ops::Sub for Size<T>
where
    T: std::ops::Sub<Output = T>,
{
    type Output = Self;

    fn sub(self, b: Self) -> Self {
        Self::new(self.width - b.width, self.height - b.height)
    }
}

impl<T> std::ops::Mul<T> for Size<T>
where
    T: std::ops::Mul<Output = T> + Copy,
{
    type Output = Self;

    fn mul(self, scale: T) -> Self {
        Self::new(self.width * scale, self.height * scale)
    }
}

impl<T> From<[T; 2]> for Size<T>
where
    T: Copy,
{
    fn from([width, height]: [T; 2]) -> Self {
        Size {
            width,
            height,
        }
    }
}

impl From<Size> for [f32; 2] {
    fn from(size: Size) -> [f32; 2] {
        [size.width, size.height]
    }
}

/// An axis-aligned rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rectangle<T = f32> {
    /// The x coordinate of the top-left corner.
    pub x: T,
    /// The y coordinate of the top-left corner.
    pub y: T,
    /// The width.
    pub width: T,
    /// The height.
    pub height: T,
}

impl<T> Rectangle<T> {
    /// Creates a new [`Rectangle`] with its top-left corner in the given
    /// position and with the provided size.
    pub fn new(top_left: Point<T>, size: Size<T>) -> Self {
        Self {
            x: top_left.x,
            y: top_left.y,
            width: size.width,
            height: size.height,
        }
    }

    /// Creates a new [`Rectangle`] with the same position and size of the
    /// given one.
    pub fn with_size(size: Size<T>) -> Self
    where
        T: Default,
    {
        Self {
            x: T::default(),
            y: T::default(),
            width: size.width,
            height: size.height,
        }
    }
}

impl Rectangle<f32> {
    /// An infinite [`Rectangle`] — useful to describe "no bounds".
    pub const INFINITE: Self = Self {
        x: f32::NEG_INFINITY,
        y: f32::NEG_INFINITY,
        width: f32::INFINITY,
        height: f32::INFINITY,
    };

    /// Creates a new [`Rectangle`] from its top-left corner and its
    /// bottom-right corner.
    pub fn with_corners(
        top_left: Point,
        bottom_right: Point,
    ) -> Self {
        Self {
            x: top_left.x,
            y: top_left.y,
            width: bottom_right.x - top_left.x,
            height: bottom_right.y - top_left.y,
        }
    }

    /// Creates a new axis-aligned [`Rectangle`] from three given vertices.
    ///
    /// The rotation of the resulting [`Rectangle`] will be the angle of the
    /// first two vertices. The third vertex will be used to determine the
    /// size of the [`Rectangle`].
    pub fn with_vertices(
        top_left: Point,
        top_right: Point,
        bottom_left: Point,
    ) -> (Rectangle, Radians) {
        let width = top_left.distance(top_right);
        let height = top_left.distance(bottom_left);
        let rotation =
            (top_right.y - top_left.y).atan2(top_right.x - top_left.x);

        (
            Rectangle {
                x: top_left.x,
                y: top_left.y,
                width,
                height,
            },
            Radians(rotation),
        )
    }

    /// Returns the position of the top left corner of the [`Rectangle`].
    pub fn position(&self) -> Point {
        Point::new(self.x, self.y)
    }

    /// Returns the [`Point`] at the center of the [`Rectangle`].
    pub fn center(&self) -> Point {
        Point::new(self.center_x(), self.center_y())
    }

    /// Returns the X coordinate of the [`Point`] at the center of the
    /// [`Rectangle`].
    pub fn center_x(&self) -> f32 {
        self.x + self.width / 2.0
    }

    /// Returns the Y coordinate of the [`Point`] at the center of the
    /// [`Rectangle`].
    pub fn center_y(&self) -> f32 {
        self.y + self.height / 2.0
    }

    /// Returns the position of the top right corner of the [`Rectangle`].
    pub fn top_right(&self) -> Point {
        Point::new(self.x + self.width, self.y)
    }

    /// Returns the position of the bottom left corner of the [`Rectangle`].
    pub fn bottom_left(&self) -> Point {
        Point::new(self.x, self.y + self.height)
    }

    /// Returns the position of the bottom right corner of the [`Rectangle`].
    pub fn bottom_right(&self) -> Point {
        Point::new(self.x + self.width, self.y + self.height)
    }

    /// Returns the [`Size`] of the [`Rectangle`].
    pub fn size(&self) -> Size {
        Size::new(self.width, self.height)
    }

    /// Returns the area of the [`Rectangle`].
    pub fn area(&self) -> f32 {
        self.width * self.height
    }

    /// Returns true if the given [`Point`] lies within the [`Rectangle`].
    pub fn contains(&self, point: Point) -> bool {
        self.x <= point.x
            && point.x < self.x + self.width
            && self.y <= point.y
            && point.y < self.y + self.height
    }

    /// Returns true if the current [`Rectangle`] is completely within the given
    /// `container` [`Rectangle`].
    pub fn is_within(&self, container: &Rectangle) -> bool {
        container.contains(self.position())
            && container.contains(self.bottom_right())
    }

    /// Returns true if the given [`Rectangle`] intersects `self`.
    pub fn intersects(&self, other: &Rectangle) -> bool {
        self.x < other.x + other.width
            && other.x < self.x + self.width
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }

    /// Computes the intersection with the given [`Rectangle`].
    pub fn intersection(&self, other: &Rectangle) -> Option<Rectangle> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);

        let lower_right_x = (self.x + self.width).min(other.x + other.width);
        let lower_right_y = (self.y + self.height).min(other.y + other.height);

        let width = lower_right_x - x;
        let height = lower_right_y - y;

        if width > 0.0 && height > 0.0 {
            Some(Rectangle {
                x,
                y,
                width,
                height,
            })
        } else {
            None
        }
    }

    /// Returns the [`Rectangle`] expanded by the given padding — same signature
    /// as `iced_core::Rectangle::expand`.
    pub fn expand(self, padding: impl Into<Padding>) -> Self {
        let padding = padding.into();
        Self {
            x: self.x - padding.left,
            y: self.y - padding.top,
            width: self.width + padding.horizontal(),
            height: self.height + padding.vertical(),
        }
    }

    /// Rotates the [`Rectangle`] and returns the smallest [`Rectangle`]
    /// containing it.
    pub fn rotate(self, rotation: Radians) -> Rectangle {
        let size = self.size().rotate(rotation);
        let position = Point {
            x: self.center_x() - size.width / 2.0,
            y: self.center_y() - size.height / 2.0,
        };

        Self::new(position, size)
    }

    /// Snaps the [`Rectangle`] to __unsigned__ integer coordinates.
    pub fn snap(self) -> Option<Rectangle<u32>> {
        let width = self.width as i64 as u32;
        let height = self.height as i64 as u32;
        let top_left = self.position().snap()?;

        let bottom_right = self.bottom_right().snap()?;
        let x = bottom_right.x.saturating_sub(width);
        let y = bottom_right.y.saturating_sub(height);

        Some(Rectangle {
            x: top_left.x.min(x),
            y: top_left.y.min(y),
            width,
            height,
        })
    }

    /// Computes the union with the given [`Rectangle`].
    pub fn union(&self, other: &Rectangle) -> Rectangle {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);

        let lower_right_x = (self.x + self.width).max(other.x + other.width);
        let lower_right_y = (self.y + self.height).max(other.y + other.height);

        Rectangle {
            x,
            y,
            width: lower_right_x - x,
            height: lower_right_y - y,
        }
    }

    /// Returns whether the [`Rectangle`] has finite dimensions.
    pub fn is_finite(&self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
    }
}

impl Point {
    /// Snaps the [`Point`] to __unsigned__ integer coordinates.
    pub fn snap(self) -> Option<Point<u32>> {
        u32::try_from(self.x as i64)
            .ok()
            .zip(u32::try_from(self.y as i64).ok())
            .map(|(x, y)| Point::new(x, y))
    }
}

impl std::ops::Add<Vector> for Rectangle {
    type Output = Rectangle;

    fn add(self, translation: Vector) -> Self {
        Rectangle {
            x: self.x + translation.x,
            y: self.y + translation.y,
            ..self
        }
    }
}

impl std::ops::Sub<Vector> for Rectangle {
    type Output = Rectangle;

    fn sub(self, translation: Vector) -> Self {
        Rectangle {
            x: self.x - translation.x,
            y: self.y - translation.y,
            ..self
        }
    }
}

impl std::ops::Mul<Transformation> for Point {
    type Output = Self;

    fn mul(self, transformation: Transformation) -> Self {
        let point = transformation
            .0
            .mul_vec4(glam::Vec4::new(self.x, self.y, 1.0, 1.0));

        Point::new(point.x, point.y)
    }
}

impl std::ops::Mul<Transformation> for Vector {
    type Output = Self;

    fn mul(self, transformation: Transformation) -> Self {
        let new_vector = transformation
            .0
            .mul_vec4(glam::Vec4::new(self.x, self.y, 1.0, 0.0));

        Vector::new(new_vector.x, new_vector.y)
    }
}

impl std::ops::Mul<Transformation> for Size {
    type Output = Self;

    fn mul(self, transformation: Transformation) -> Self {
        let new_size = transformation.0.mul_vec4(glam::Vec4::new(
            self.width,
            self.height,
            1.0,
            0.0,
        ));

        Size::new(new_size.x, new_size.y)
    }
}

impl std::ops::Mul<Transformation> for Rectangle {
    type Output = Self;

    fn mul(self, transformation: Transformation) -> Self {
        let position = self.position();
        let size = self.size();

        Self::new(position * transformation, size * transformation)
    }
}

/// A color in the sRGB color space.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Color {
    /// Red component, 0.0 - 1.0
    pub r: f32,
    /// Green component, 0.0 - 1.0
    pub g: f32,
    /// Blue component, 0.0 - 1.0
    pub b: f32,
    /// Transparency, 0.0 - 1.0
    pub a: f32,
}

impl Color {
    /// The black color.
    pub const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };

    /// The white color.
    pub const WHITE: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };

    /// The transparent color.
    pub const TRANSPARENT: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };

    /// Creates a new [`Color`] from RGB components.
    pub const fn from_rgb(r: f32, g: f32, b: f32) -> Color {
        Color { r, g, b, a: 1.0 }
    }

    /// Creates a new [`Color`] from RGBA components.
    pub const fn from_rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
        Color { r, g, b, a }
    }

    /// Creates a new [`Color`] from u8 RGB components.
    pub fn from_rgb8(r: u8, g: u8, b: u8) -> Color {
        Color::from_rgba8(r, g, b, 1.0)
    }

    /// Creates a new [`Color`] from u8 RGBA components.
    pub fn from_rgba8(r: u8, g: u8, b: u8, a: f32) -> Color {
        Color {
            r: f32::from(r) / 255.0,
            g: f32::from(g) / 255.0,
            b: f32::from(b) / 255.0,
            a,
        }
    }

    /// Returns the [`Color`] as an `[r, g, b, a]` array.
    pub fn into_rgba8(self) -> [u8; 4] {
        [
            (self.r.clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.g.clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.b.clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        ]
    }

    /// Converts the [`Color`] into its linear values.
    pub fn into_linear(self) -> [f32; 4] {
        fn linear_component(c: f32) -> f32 {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }

        [
            linear_component(self.r),
            linear_component(self.g),
            linear_component(self.b),
            self.a,
        ]
    }

    /// Converts the [`Color`] into its sRGB values.
    pub fn into_srgb(self) -> [f32; 4] {
        fn srgb_component(c: f32) -> f32 {
            if c <= 0.0031308 {
                c * 12.92
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            }
        }

        [
            srgb_component(self.r),
            srgb_component(self.g),
            srgb_component(self.b),
            self.a,
        ]
    }

    /// Inverts the [`Color`] in-place.
    pub fn invert(&mut self) {
        self.r = 1.0f32 - self.r;
        self.b = 1.0f32 - self.g;
        self.g = 1.0f32 - self.b;
    }

    /// Returns the inverted [`Color`].
    pub fn inverse(self) -> Color {
        Color::new(1.0f32 - self.r, 1.0f32 - self.g, 1.0f32 - self.b, self.a)
    }

    /// Scales the alpha channel of the [`Color`] by the given factor.
    pub fn scale_alpha(self, factor: f32) -> Color {
        Color {
            a: self.a * factor,
            ..self
        }
    }

    /// Computes the relative contrast between colors.
    ///
    /// All channels should be between 0.0 and 1.0.
    pub fn relative_contrast(self, other: Color) -> f32 {
        let luminance = |color: Color| {
            0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b
        };

        let lum_a = luminance(self);
        let lum_b = luminance(other);
        let (lighter, darker) = if lum_a > lum_b {
            (lum_a, lum_b)
        } else {
            (lum_b, lum_a)
        };

        (lighter + 0.05) / (darker + 0.05)
    }

    /// Creates a new [`Color`] from RGBA components.
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Color {
        Color { r, g, b, a }
    }
}

impl From<[f32; 3]> for Color {
    fn from([r, g, b]: [f32; 3]) -> Self {
        Color::new(r, g, b, 1.0)
    }
}

impl From<[f32; 4]> for Color {
    fn from([r, g, b, a]: [f32; 4]) -> Self {
        Color::new(r, g, b, a)
    }
}

/// An angle in radians.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Radians(pub f32);

impl From<f32> for Radians {
    fn from(radians: f32) -> Self {
        Self(radians)
    }
}

impl From<Radians> for f32 {
    fn from(radians: Radians) -> Self {
        radians.0
    }
}

impl From<Degrees> for Radians {
    fn from(degrees: Degrees) -> Self {
        Self(degrees.to_radians())
    }
}

impl std::ops::Add for Radians {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0)
    }
}

impl std::ops::AddAssign for Radians {
    fn add_assign(&mut self, rhs: Self) {
        self.0 += rhs.0;
    }
}

impl std::ops::Sub for Radians {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0)
    }
}

impl std::ops::Mul<f32> for Radians {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self {
        Self(self.0 * rhs)
    }
}

impl std::ops::Div<f32> for Radians {
    type Output = Self;

    fn div(self, rhs: f32) -> Self {
        Self(self.0 / rhs)
    }
}

/// An angle in degrees.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Degrees(pub f32);

impl From<Degrees> for f32 {
    fn from(degrees: Degrees) -> Self {
        degrees.0
    }
}

impl Degrees {
    /// Converts the [`Degrees`] into radians.
    pub fn to_radians(self) -> f32 {
        self.0 * std::f32::consts::PI / 180.0
    }
}

/// A 2D transformation matrix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transformation(glam::Mat4);

impl Transformation {
    /// A [`Transformation`] that preserves whatever is transformed.
    pub const IDENTITY: Self = Self(glam::Mat4::IDENTITY);

    /// Creates an orthographic projection.
    #[rustfmt::skip]
    pub fn orthographic(width: u32, height: u32) -> Self{
        Self(glam::Mat4::orthographic_rh_gl(
            0.0, width as f32,
            height as f32, 0.0,
            -1.0, 1.0
        ))
    }

    /// Creates a translate transformation.
    pub fn translate(x: f32, y: f32) -> Self {
        Self(glam::Mat4::from_translation(glam::Vec3::new(x, y, 0.0)))
    }

    /// Creates a uniform scaling transformation.
    pub fn scale(scaling: f32) -> Self {
        Self(glam::Mat4::from_scale(glam::Vec3::new(
            scaling, scaling, 1.0,
        )))
    }

    /// Returns the inverse of the [`Transformation`].
    pub fn inverse(self) -> Self {
        Self(self.0.inverse())
    }

    /// Returns the scale factor of the [`Transformation`].
    pub fn scale_factor(&self) -> f32 {
        self.0.x_axis.x
    }

    /// Returns the translation of the [`Transformation`].
    pub fn translation(&self) -> Vector {
        Vector::new(self.0.w_axis.x, self.0.w_axis.y)
    }
}

impl Default for Transformation {
    fn default() -> Self {
        Transformation::IDENTITY
    }
}

impl std::ops::Mul for Transformation {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        Self(self.0 * rhs.0)
    }
}

impl AsRef<[f32; 16]> for Transformation {
    fn as_ref(&self) -> &[f32; 16] {
        self.0.as_ref()
    }
}

impl From<Transformation> for [f32; 16] {
    fn from(t: Transformation) -> [f32; 16] {
        *t.as_ref()
    }
}

impl From<Transformation> for glam::Mat4 {
    fn from(transformation: Transformation) -> Self {
        transformation.0
    }
}

/// An amount of logical pixels.
///
/// Normally used to represent an amount of space, or the size of some text.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Pixels(pub f32);

impl From<Pixels> for f32 {
    fn from(pixels: Pixels) -> Self {
        pixels.0
    }
}

impl From<Pixels> for u32 {
    fn from(pixels: Pixels) -> Self {
        f32::from(pixels) as Self
    }
}

impl From<Pixels> for u16 {
    fn from(pixels: Pixels) -> Self {
        f32::from(pixels) as Self
    }
}

impl From<f32> for Pixels {
    fn from(amount: f32) -> Self {
        Self(amount)
    }
}

impl From<u32> for Pixels {
    fn from(amount: u32) -> Self {
        Self(amount as f32)
    }
}

impl From<u16> for Pixels {
    fn from(amount: u16) -> Self {
        Self(f32::from(amount))
    }
}

impl From<i32> for Pixels {
    fn from(amount: i32) -> Self {
        Self(amount as f32)
    }
}

impl std::ops::Add for Pixels {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Pixels(self.0 + rhs.0)
    }
}

impl std::ops::Sub for Pixels {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Pixels(self.0 - rhs.0)
    }
}

impl std::ops::Mul<f32> for Pixels {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self {
        Pixels(self.0 * rhs)
    }
}

impl std::ops::Div<f32> for Pixels {
    type Output = Self;

    fn div(self, rhs: f32) -> Self {
        Pixels(self.0 / rhs)
    }
}

/// An amount of space to pad an element with.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Padding {
    /// Top padding
    pub top: f32,
    /// Right padding
    pub right: f32,
    /// Bottom padding
    pub bottom: f32,
    /// Left padding
    pub left: f32,
}

impl Padding {
    /// Padding of zero
    pub const ZERO: Self = Self::new(0.0);

    /// Create a uniform [`Padding`] for each side.
    pub const fn new(padding: f32) -> Padding {
        Padding {
            top: padding,
            right: padding,
            bottom: padding,
            left: padding,
        }
    }

    /// Sets the [`Padding::top`] value of the [`Padding`].
    pub fn top(mut self, value: f32) -> Self {
        self.top = value;
        self
    }

    /// Sets the [`Padding::right`] value of the [`Padding`].
    pub fn right(mut self, value: f32) -> Self {
        self.right = value;
        self
    }

    /// Sets the [`Padding::bottom`] value of the [`Padding`].
    pub fn bottom(mut self, value: f32) -> Self {
        self.bottom = value;
        self
    }

    /// Sets the [`Padding::left`] value of the [`Padding`].
    pub fn left(mut self, value: f32) -> Self {
        self.left = value;
        self
    }

    /// Returns the total amount of vertical [`Padding`].
    pub fn vertical(self) -> f32 {
        self.top + self.bottom
    }

    /// Returns the total amount of horizontal [`Padding`].
    pub fn horizontal(self) -> f32 {
        self.left + self.right
    }

    /// Fits the [`Padding`] between the provided `inner` and `outer` [`Size`].
    pub fn fit(self, inner: Size, outer: Size) -> Padding {
        let available = Size::new(
            (outer.width - inner.width).max(0.0),
            (outer.height - inner.height).max(0.0),
        );

        Padding {
            top: self.top.min(available.height),
            right: self.right.min(available.width),
            bottom: self.bottom.min(available.height),
            left: self.left.min(available.width),
        }
    }

    /// Shrinks the [`Size`] to account for the [`Padding`].
    pub fn shrink(self, size: Size) -> Size {
        Size::new(
            self.left.max(size.width - self.horizontal()),
            self.top.max(size.height - self.vertical()),
        )
    }
}

impl From<f32> for Padding {
    fn from(p: f32) -> Self {
        Padding::new(p)
    }
}

impl From<i32> for Padding {
    fn from(p: i32) -> Self {
        Padding::new(p as f32)
    }
}

impl From<[f32; 1]> for Padding {
    fn from(p: [f32; 1]) -> Self {
        Padding::new(p[0])
    }
}

impl From<[f32; 2]> for Padding {
    fn from(p: [f32; 2]) -> Self {
        Padding {
            top: p[0],
            bottom: p[0],
            left: p[1],
            right: p[1],
        }
    }
}

impl From<[f32; 4]> for Padding {
    fn from(p: [f32; 4]) -> Self {
        Padding {
            top: p[0],
            right: p[1],
            bottom: p[2],
            left: p[3],
        }
    }
}

/// Alignment.
pub mod alignment {
    /// Alignment on the axis of a container.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum Horizontal {
        /// Align to the left edge.
        Left,

        /// Align to the horizontal center.
        Center,

        /// Align to the right edge.
        Right,
    }

    /// Alignment on the vertical axis of a container.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum Vertical {
        /// Align to the top edge.
        Top,

        /// Align to the vertical center.
        Center,

        /// Align to the bottom edge.
        Bottom,
    }
}

/// Borders — vendored `iced_core::border`.
pub mod border {
    use super::Pixels;

    /// The border radii for the corners of a graphics primitive in the order:
    /// top-left, top-right, bottom-right, bottom-left.
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    pub struct Radius {
        /// Top left radius
        pub top_left: f32,
        /// Top right radius
        pub top_right: f32,
        /// Bottom right radius
        pub bottom_right: f32,
        /// Bottom left radius
        pub bottom_left: f32,
    }

    /// Creates a new [`Radius`] with the same value for each corner.
    pub fn radius(value: impl Into<Pixels>) -> Radius {
        Radius::new(value)
    }

    /// Creates a new [`Radius`] with the given top left value.
    pub fn top_left(value: impl Into<Pixels>) -> Radius {
        Radius::default().top_left(value)
    }

    /// Creates a new [`Radius`] with the given top right value.
    pub fn top_right(value: impl Into<Pixels>) -> Radius {
        Radius::default().top_right(value)
    }

    /// Creates a new [`Radius`] with the given bottom right value.
    pub fn bottom_right(value: impl Into<Pixels>) -> Radius {
        Radius::default().bottom_right(value)
    }

    /// Creates a new [`Radius`] with the given bottom left value.
    pub fn bottom_left(value: impl Into<Pixels>) -> Radius {
        Radius::default().bottom_left(value)
    }

    /// Creates a new [`Radius`] with the given value as top left and top right.
    pub fn top(value: impl Into<Pixels>) -> Radius {
        Radius::default().top(value)
    }

    /// Creates a new [`Radius`] with the given value as bottom left and bottom right.
    pub fn bottom(value: impl Into<Pixels>) -> Radius {
        Radius::default().bottom(value)
    }

    /// Creates a new [`Radius`] with the given value as top left and bottom left.
    pub fn left(value: impl Into<Pixels>) -> Radius {
        Radius::default().left(value)
    }

    /// Creates a new [`Radius`] with the given value as top right and bottom right.
    pub fn right(value: impl Into<Pixels>) -> Radius {
        Radius::default().right(value)
    }

    impl Radius {
        /// Creates a new [`Radius`] with the same value for each corner.
        pub fn new(value: impl Into<Pixels>) -> Self {
            let value = value.into().0;

            Self {
                top_left: value,
                top_right: value,
                bottom_right: value,
                bottom_left: value,
            }
        }

        /// A [`Radius`] of 0.
        pub const ZERO: Self = Self {
            top_left: 0.0,
            top_right: 0.0,
            bottom_right: 0.0,
            bottom_left: 0.0,
        };

        /// Sets the top left value of the [`Radius`].
        pub fn top_left(self, value: impl Into<Pixels>) -> Self {
            Self {
                top_left: value.into().0,
                ..self
            }
        }

        /// Sets the top right value of the [`Radius`].
        pub fn top_right(self, value: impl Into<Pixels>) -> Self {
            Self {
                top_right: value.into().0,
                ..self
            }
        }

        /// Sets the bottom right value of the [`Radius`].
        pub fn bottom_right(self, value: impl Into<Pixels>) -> Self {
            Self {
                bottom_right: value.into().0,
                ..self
            }
        }

        /// Sets the bottom left value of the [`Radius`].
        pub fn bottom_left(self, value: impl Into<Pixels>) -> Self {
            Self {
                bottom_left: value.into().0,
                ..self
            }
        }

        /// Sets the top left and top right values of the [`Radius`].
        pub fn top(self, value: impl Into<Pixels>) -> Self {
            let value = value.into().0;

            Self {
                top_left: value,
                top_right: value,
                ..self
            }
        }

        /// Sets the bottom left and bottom right values of the [`Radius`].
        pub fn bottom(self, value: impl Into<Pixels>) -> Self {
            let value = value.into().0;

            Self {
                bottom_left: value,
                bottom_right: value,
                ..self
            }
        }

        /// Sets the top left and bottom left values of the [`Radius`].
        pub fn left(self, value: impl Into<Pixels>) -> Self {
            let value = value.into().0;

            Self {
                top_left: value,
                bottom_left: value,
                ..self
            }
        }

        /// Sets the top right and bottom right values of the [`Radius`].
        pub fn right(self, value: impl Into<Pixels>) -> Self {
            let value = value.into().0;

            Self {
                top_right: value,
                bottom_right: value,
                ..self
            }
        }
    }

    impl From<f32> for Radius {
        fn from(radius: f32) -> Self {
            Radius::new(radius)
        }
    }

    impl From<u8> for Radius {
        fn from(r: u8) -> Self {
            Self::from(f32::from(r))
        }
    }

    impl From<u16> for Radius {
        fn from(r: u16) -> Self {
            Self::from(f32::from(r))
        }
    }

    impl From<u32> for Radius {
        fn from(r: u32) -> Self {
            Self::from(r as f32)
        }
    }

    impl From<i32> for Radius {
        fn from(r: i32) -> Self {
            Self::from(r as f32)
        }
    }

    impl From<f64> for Radius {
        fn from(r: f64) -> Self {
            Self::from(r as f32)
        }
    }

    impl From<[f32; 1]> for Radius {
        fn from(radii: [f32; 1]) -> Self {
            Radius::new(radii[0])
        }
    }

    impl From<[f32; 2]> for Radius {
        fn from(radii: [f32; 2]) -> Self {
            Radius {
                top_left: radii[0],
                top_right: radii[0],
                bottom_right: radii[1],
                bottom_left: radii[1],
            }
        }
    }

    impl From<[f32; 3]> for Radius {
        fn from(radii: [f32; 3]) -> Self {
            Radius {
                top_left: radii[0],
                top_right: radii[1],
                bottom_right: radii[2],
                bottom_left: radii[1],
            }
        }
    }

    impl From<[f32; 4]> for Radius {
        fn from(radii: [f32; 4]) -> Self {
            Radius {
                top_left: radii[0],
                top_right: radii[1],
                bottom_right: radii[2],
                bottom_left: radii[3],
            }
        }
    }

    impl From<Radius> for [f32; 4] {
        fn from(radii: Radius) -> Self {
            [
                radii.top_left,
                radii.top_right,
                radii.bottom_right,
                radii.bottom_left,
            ]
        }
    }

    impl std::ops::Mul<f32> for Radius {
        type Output = Self;

        fn mul(self, rhs: f32) -> Self::Output {
            Self {
                top_left: self.top_left * rhs,
                top_right: self.top_right * rhs,
                bottom_right: self.bottom_right * rhs,
                bottom_left: self.bottom_left * rhs,
            }
        }
    }
}

impl std::ops::Mul<f32> for Rectangle<f32> {
    type Output = Self;

    fn mul(self, scale: f32) -> Self {
        Self {
            x: self.x * scale,
            y: self.y * scale,
            width: self.width * scale,
            height: self.height * scale,
        }
    }
}

pub use border::Radius;

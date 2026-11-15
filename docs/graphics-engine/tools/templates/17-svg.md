# 17. Getting art in: SVG

So far every shape has been typed in as code, which is fine for a test scene and
useless for a game. The fastest way to start producing real outlines is an existing
vector editor, and Inkscape's native format, SVG, happens to be plain text.

The importer is deliberately small. It reads the paths in a file and adds them to a
`ShapeBook`. It's not a general SVG renderer, and shouldn't try to be: SVG is a huge
standard, and you control the files. A few one-time steps in Inkscape get the file
into the simple form this code reads:

1. Select everything and use **Path > Object to Path**, which replaces shapes and
   arcs with plain paths.
2. **Ungroup** until there are no groups left, and make sure each object has no
   transform. Inkscape's preferences have a setting to store transforms optimized, so
   that they're applied to the points.
3. Give each path a useful **id**, which is how your game code will find it.

## Reading numbers

SVG path data is a compact string like `M 10,20 l 5-3 q 1,1 2,0 z`. Its number syntax
has a couple of traps: `1-2` is two numbers, and so is `.5.5`.

Here's a parsing style worth copying. The reader keeps the first problem it finds and
jumps to the end of its input. So the code driving it never checks for errors while
reading. It reads what it wants to read, and asks once at the end whether anything
went wrong.

<<< src/Waffle/Curves/svg.lilac#uses,error >>>

<<< src/Waffle/Curves/svg.lilac#reader >>>

It's a `scoped structure` because it holds a `StringByteView`, which is a view into
the string it's reading and mustn't outlive it.

## From cubics to quadratics

Inkscape's curves are cubics, and the renderer only draws quadratics, so each cubic has
to be approximated. A standard bound says how well a quadratic can match a cubic, by
the size of the cubic's third difference:

```text
error <= (sqrt(3) / 36) * |p3 - 3*p2 + 3*p1 - p0|
```

That constant is the 0.0481125 in the code. If the bound is within tolerance, use the
single best-fit quadratic, whose control point is `(3p1 - p0 + 3p2 - p3) / 4`. If not,
split the cubic in half at its midpoint, and try each half. Since each halving reduces
the third difference by a factor of 8, this stops quickly. A tolerance of 0.1 units is
well below a pixel.

<<< src/Waffle/Curves/svg.lilac#cubic >>>

## The path grammar

M, L, H, V, Q, C and Z, each with an uppercase absolute and lowercase relative form.
Repeated coordinate pairs after a command repeat that command, so `M 0 0 10 10` means a
move and then a line. Every subpath is closed, whether it says so or not, since an open
outline has no inside.

<<< src/Waffle/Curves/svg.lilac#path >>>

Arcs (A) and the smooth forms (S, T) are refused, with the offset of the problem. Object
to Path removes them. The error is what `else error: SvgError` delivers, and Lilac makes
the caller handle it.

## The file

A real XML parser would be overkill for files you've made yourself. All that's needed
is to find each `<path`, and pull out three attributes. Colours in `style` attributes
are sRGB bytes, so they're converted to linear light on the way in, the same way the
colours a shader works in are.

<<< src/Waffle/Curves/svg.lilac#file >>>

And the tests, which is where the error offsets and the parser's behaviour are pinned
down.

<<< src/Waffle/Curves/svg.lilac#tests >>>

## Using it

```lilac
text: String = String.new(load_your_file())
shapes: List[SvgShape] = read_svg(text)
i: Int = 0
loop if i < shapes.get_count() {
    first: Int = book.mark()
    add_svg_path(ref book, shapes.read(i).d, 0.1) else -> e: SvgError {
        print_error($"{shapes.read(i).id}: {e.what}, at byte {e.offset}\n")
        return
    }
    index: Uint32 = book.finish(first, 8, 1.0, your_style)
    // Remember that `shapes.read(i).id` now means shape `index`.
    i += 1
}
```

This parser has passed its tests, but it hasn't yet been tried on a file saved by
Inkscape itself. Expect to find some attribute or number format it doesn't handle yet
the first time you do. They'll be simple fixes, but do it early.

## Beyond SVG

For a real production, consider what an artist still has to do by hand:

- Choose bands, texture resolution and a `NormalStyle` for every shape. Have the cook
  tool take those from an id convention or a sidecar file.
- Set materials, depths and colours per shape.
- Author animation and proxy meshes.

The right long-term answer is an editor of your own, which is a real project, one that
probably takes more time than the renderer did. That's why chapter 5
called art tools the biggest risk. The roadmap in chapter 23 comes back to this.

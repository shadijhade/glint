//! The guide's topic about figures: people, animals and machines, and how few shapes one of them takes.

/// What the topic says.
pub const FIGURES: &str = r#"# People, animals and machines

A figure is what people remember of a theme, and what goes wrong most often. A few large shapes in the right places are
a girl in the wind. A hundred small ones in the wrong places are nothing.

## Where one belongs
- In the header, x 1750 to 1980, as high as the header or cut off by its foot. As a part of "head", or as a sticker of
  its own at its right end: "head", or "breakout" to have hair, ears or a wing go out over its top.
- At the foot of the sidebar, 90 to 150 high, with "keepsClear": something small that rests there.
- As a sign: a head from the side, or a paw. In 20 pixels nothing more can be seen.
Whole people are for far away. Near to us show them from the waist up: then the head is a third of the drawing's height.

## Before you draw
1. One line goes through the whole body and says what it does: a bow into the wind, a leap, a curl for sleep. Nobody
   stands like a post.
2. The outline alone has to say who it is and what it does. Think of it all in black: is it still a cat that stretches?
   What sticks out says it: ears, a tail, hair, a hat, a scarf, a hand that is lifted.
3. Where does the light of your scene come from? Everything on that side has its rim, everything on the other its shade.
4. Which way does the wind go? Hair, cloth and tail follow it all together, mostly toward the name.

## How to build one, as cel animation does
- From the back to the front, each part as one closed shape in a flat color: legs, body, arm, neck, back hair, head,
  front hair, scarf. They overlap: no gap, and no edge that only just meets another one.
- On each large part one shape of shade with a hard edge, in a darker and colder tone of the same color and not in
  black. It covers a third to a half of the part, away from the light.
- On the light's side a thin crescent in the color of the light, broad at the top and pointed at both ends. This rim
  takes a figure off its ground, by night too.
- Lines only where the shapes don't say it, in a dark tone of the part beside them, and never of one width: draw them
  as thin shapes that end in points.
- Curves go through few points. Whatever grows or hangs ends in a point: hair, fur, folds, feathers.

## People
- The head is a sixth or seventh of a grown figure's height, and a third of a small, sweet one. The shoulders are two to
  three heads wide.
- Hair is four to nine large pointed locks that all follow one movement, with a band of light over them where the head
  is round, and two or three thin strands that fly on their own.
- A face under 40 pixels has two short dark strokes for eyes and nothing else. Seen from the back or from the side a
  figure needs none, and that is mostly the better picture: it looks at what the scene shows. A larger face: the eyes
  halfway down the head, one eye's width apart, a thick upper lid, a tall dark iris that is lighter at its foot, one
  spot of light. The nose is a dot, the mouth a short line.
- Hands are in sleeves, in pockets, round a cup, or behind something.
- Cloth is one shape with two or three folds that begin where it is pulled: at the belt, the elbow, the knot.
- Dressed, and nobody who is known: no hero, costume, mask or emblem of a series, a film or a game, however much the
  person loves it. Take what they love in it, its light, its speed, its mood, and invent somebody who could live there.

## Animals
Ears, back and tail say which one it is. A sleeping cat is an egg with two ears and a tail round it. A bird is a drop
with a wedge. A whale is one long bow with a white belly. The eyes are closed, or a dot with a light in it.

## Machines
Three sizes of shapes: a few large, some middle ones, and small ones only in two or three places close together. Every
plate has a light side, a dark side and a bright edge. Seams are thin and dark. One lamp or visor glows, and lights what
is beside it.

## One to learn from
A girl who looks into the evening, from behind, in eleven shapes. In this order: coat, its shade, its rim; inside of the
collar; a strand; hair, its shade, its light, its rim; scarf, its shade. Put into a header it is 95 units high:
<svg viewBox='0 0 120 140'>
<path d='M64 70C80 62 98 66 104 78C110 92 113 116 114 140H40C41 112 46 84 64 70z' fill='#c8553d'/>
<path d='M64 70C52 80 44 104 40 140H70C66 112 65 92 74 76z' fill='#8f3636'/>
<path d='M104 78C110 92 113 116 114 140H111C110 116 107 95 100 74z' fill='#ffcf94'/>
<path d='M58 77C58 62 92 58 99 62L94 76C82 82 68 82 58 77z' fill='#a08a70'/>
<path d='M52 23C40 31 27 34 13 31C26 37 42 37 54 29z' fill='#3b3f73'/>
<path d='M78 12C92 12 101 24 100 40C99 50 97 60 92 68C80 72 66 68 52 78C42 85 28 88 14 84C26 81 34 75 39 67C28 71 15 68
6 60C20 61 32 55 38 45C31 47 24 45 19 40C32 40 42 34 48 26C55 16 66 12 78 12z' fill='#3b3f73'/>
<path d='M92 68C80 72 66 68 52 78C42 85 28 88 14 84C30 82 42 72 50 60C38 68 20 69 6 60C24 62 40 54 50 40C52 53 66 61 80
59C86 60 90 62 92 68z' fill='#262a55'/>
<path d='M56 27C64 19 80 17 92 25C82 23 68 25 58 34C52 40 46 43 40 44C48 40 52 33 56 27zM66 36C74 31 84 31 91 35C82 35 74
36 66 36z' fill='#7f86c4'/>
<path d='M83 12.5C95 15 101 26 100 40C99 50 97 60 92 68C96 57 97.5 48 97 38C96 26 91 17 83 12.5z' fill='#ffdca8'/>
<path d='M60 65C72 74 90 74 99 62L104 74C92 87 70 86 58 77zM66 71C50 74 38 92 16 94C28 103 50 100 72 82z' fill='#f2e6cf'/>
<path d='M58 77C70 86 92 87 104 74L102 70C90 81 72 81 60 74zM16 94C28 103 50 100 72 82L68 80C52 92 34 98 16 94z'
fill='#c9b394'/></svg>

## Until it is right
Draw it alone first, with `draw` and "for": "later": the first picture has it large. Look at the outline, then at the
proportions, then at the light, and draw it again under the same name until nobody would ask what it is. If a face or a
hand doesn't come out well, turn the figure round. Only then put it into the header."#;

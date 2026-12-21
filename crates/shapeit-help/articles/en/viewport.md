# The 3D view

The view shows the model on a grid lying in the XY plane, with Z pointing up. The X axis is red, Y green and Z blue; the darker half of each axis is its negative side.

## Moving around

| Action | Mouse | Touchpad or touch screen |
|---|---|---|
| Turn the view | Drag with the right button | — |
| Move the view | Drag with the middle button, or Shift + right button | Two fingers |
| Zoom | Wheel, towards the pointer | Pinch |

The grid adapts as you zoom: its finest lines fade out before they get too dense, and every tenth line is stronger.

## Standard views

Click a face of the cube in the top right corner, or use **View**:

| View | Key |
|---|---|
| Show all | F |
| Front / Back | 1 / Ctrl+1 |
| Right / Left | 3 / Ctrl+3 |
| Top / Bottom | 7 / Ctrl+7 |
| Isometric | 0 |
| Perspective or orthographic | 5 |

On macOS use ⌘ instead of Ctrl. Keys work by their place on the keyboard, whatever the layout. While you type in a field, keys without Ctrl or ⌘ go to the field.

## Software rendering

When the graphics card cannot be used — in a virtual machine, over remote desktop, or with an old driver — ShapeIt draws with the processor instead and says so at the top of the view. Everything works, but large models turn more slowly. You can turn software rendering on yourself in **Settings → Graphics**.

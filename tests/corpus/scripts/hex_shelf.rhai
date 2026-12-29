// Hexagonal wall shelf: a honeycomb cell standing on the wall.
// Change the parameters in the step's card.
let side = param("side", 120.0, 40.0, 400.0);   // corner to centre, mm
let depth = param("depth", 150.0, 40.0, 400.0); // from the wall, mm
let wall = param("wall", 12.0, 4.0, 40.0);      // board thickness, mm

// The inner hexagon is smaller by the board thickness measured square
// to its sides: a side of a regular hexagon is cos(30°) of its corner.
let inner = side - wall / cos(PI() / 6.0);
if inner <= 0.0 {
    throw "the wall is too thick for this side";
}

let s = run("sketch.new", #{ plane: "xz" });
run("sketch.polygon", #{ sketch: s, center: [0, 0], corner: [side, 0], sides: 6 });
run("sketch.polygon", #{ sketch: s, center: [0, 0], corner: [inner, 0], sides: 6 });
// The ring between the two hexagons, pulled out from the wall.
run("model.extrude", #{ sketch: s, distance: depth, regions: [[(side + inner) / 2.0, 0.0]] });
print(`shelf ${2.0 * side} mm wide, ${depth} mm deep`);

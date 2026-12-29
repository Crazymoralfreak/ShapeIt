# Strength and optimisation

**Model → Strength and optimisation…** shows how far the part bends and where the stress is, and can take away material that does little work.

## Checking strength

1. Choose the material (PLA, aluminium, steel).
2. Click a face and press **Hold**. Pick another face, give the force in newtons and press **Load with this force**.
3. **Check strength** gives deflection, stress, safety against yield and volume. **Paint the stress on the part** colours it from blue (none) to red (the highest); a scale in MPa stands under it.

## Optimising the shape

Say what share of the volume to keep. "Keep as is" protects holes and seats; "Symmetry" and "Same along" make the shape symmetric or fit to mill from plate. **Add as a new body** adds the result and hides the studied body; undo works as usual.

## How far to trust it

The part is cut into cubic cells. Deflection of beams comes close to the formulas, while the stress at sharp corners and held edges rises as cells get finer. It is an estimate for choosing a shape, not the analysis of a critical part. A printed part is weaker across its layers: keep a margin.

## CalculiX

**CalculiX deck…** saves an `.inp`; **Check in CalculiX…** runs the `ccx` you point at on the same cells and shows its answer.

## Over MCP

The `strength` tool: `study` with held regions and loads, `optimise: true` for a new shape, `path` for an `.inp`.

//! Writes STEP files of a few of the kernel's own shapes, the seeds of the
//! `step` fuzz target. Made here, so their licence is the repository's.

use std::path::PathBuf;

use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModel};
use monstertruck_modeling::*;

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "tests/corpus/step".into()));
    std::fs::create_dir_all(&dir).expect("seed folder");
    let cube = {
        let v = builder::vertex(Point3::origin());
        let e = builder::extrude(&v, Vector3::unit_x() * 10.0);
        let f = builder::extrude(&e, Vector3::unit_y() * 10.0);
        builder::extrude(&f, Vector3::unit_z() * 10.0)
    };
    let cylinder = {
        let v = builder::vertex(Point3::new(5.0, 0.0, 0.0));
        let circle = builder::revolve(
            &v,
            Point3::origin(),
            Vector3::unit_z(),
            builder::SweepAngle::Closed,
            4,
        );
        let disc = builder::try_attach_plane(&[circle]).expect("disc");
        builder::extrude(&disc, Vector3::unit_z() * 8.0)
    };
    let sphere = {
        let v = builder::vertex(Point3::new(0.0, 0.0, 4.0));
        let arc: Wire = builder::revolve(
            &v,
            Point3::origin(),
            Vector3::unit_x(),
            builder::SweepAngle::Partial(Rad(std::f64::consts::PI)),
            3,
        );
        Solid::new(vec![builder::revolve_wire(
            &arc,
            Point3::origin(),
            Vector3::unit_z(),
            builder::SweepAngle::Closed,
            4,
        )])
    };
    for (name, solid) in [("cube", cube), ("cylinder", cylinder), ("sphere", sphere)] {
        let text = CompleteStepDisplay::new(
            StepModel::from(&solid.compress()),
            StepHeaderDescriptor::default(),
        )
        .to_string();
        std::fs::write(dir.join(format!("{name}.step")), text).expect("write seed");
    }
}

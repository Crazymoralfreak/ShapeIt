let w = param("w", 20, 1, 100);
for i in 0..4 { run("model.box", #{ size: [w, 5, 5], at: [0, i * 10, 0] }); }

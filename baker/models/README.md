# ui-cnn-2x.bin: the "AI (CNN)" upscaler

5516 float32 weights (little endian), trained from scratch on renders of this app (the old Anime4K weights are gone).

Network (source resolution): RGBA -> conv3x3 -> 8 | 3 x (CReLU 16 -> conv3x3 -> 8) | CReLU 16 -> conv3x3 -> 12.
The 12 outputs are an RGB residual for the four sub-pixels of a 2x grid, added on a clamped Catmull-Rom 2x image.
Layer layout: kernels [tap][in group of 4][out group of 4] as 4x4 blocks ([in][out]), then the biases; CReLU input
groups are the positive halves first, then the negative halves. Layer spans (floats): 296, 1160, 1160, 1160, 1740.

Training: `baker/src/bin/dataset.rs` renders the same random app state at 1.5 px/pt (Low) and 3.0 px/pt (ground truth);
`baker/src/bin/upeval.rs` upscales through the real GPU passes for comparison. Architecture idea: Anime4K (bloc97, MIT).

Measured on 40 held-out states (Low -> x2 vs a true 3.0 px/pt render): PSNR 30.13 dB (FSR-style), 30.02 (edge-aware), 32.16 (this).

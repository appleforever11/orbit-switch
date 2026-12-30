# Joy-Con 2 geometry reference

Orbit generates its own mesh in Rust. For 2.0.1 I measured the [Open Console CAD Switch 2 handheld](https://github.com/tiansongyu/open-console-cad/tree/1bed395a1c801e1657b756c82894d2aea88afde6/devices/switch2) and its [viewer mesh](https://github.com/tiansongyu/open-console-cad/blob/1bed395a1c801e1657b756c82894d2aea88afde6/site/public/models/switch2.glb). The project's original material is [MIT licensed](https://github.com/tiansongyu/open-console-cad/blob/1bed395a1c801e1657b756c82894d2aea88afde6/LICENSE). No downloaded model, personal photos or controller serial numbers are shipped.

| Reference | Application in Orbit |
| --- | --- |
| JoyRBumper | 28.9 mm radius from the top tangent at X = 107 mm, Y = 57.9 mm |
| JoyRTrigger | 28 mm radius on a separate arc with a 29.7 mm vertical center |
| JoyRRelease | 40.8 mm center height and 7.7 mm pad width |
| JoyRMagneticSpine and JoyRSL | 103.4 mm rail length and 20.4 × 5.9 mm side keys |

The CAD project describes its exterior details as approximations. Close-up hardware references informed the asymmetric release paddle, button rounding, mirrored SL/SR layout, stick caps, bottom grilles and kickstand. Dimensions guide the visualization and are unsuitable for fabrication.

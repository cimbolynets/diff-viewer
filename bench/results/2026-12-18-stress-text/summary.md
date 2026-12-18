Medians across runs. Frame interval p95 in ms; jank = share of frames over 1.5× vsync.

### normal

| prototype | runs | first frame ms | RSS MB | CPU s | scroll fps / p95 / jank | fling fps / p95 / jank | jumps fps / p95 / jank | search fps / p95 / jank |
|---|---|---|---|---|---|---|---|---|
| appkit | 1 | 391 | 190 | 6.01 | 133 / 13.9 / 20% | 135 / 13.9 / 19% | 137 / 11.5 / 9% | 135 / 13.9 / 20% |
| egui | 1 | 310 | 164 | 3.80 | 93 / 14.1 / 54% | 90 / 14.2 / 59% | 89 / 14.2 / 62% | 93 / 14.1 / 55% |
| gpui | 1 | 295 | 140 | 4.95 | 107 / 14.0 / 35% | 99 / 14.0 / 46% | 103 / 14.0 / 40% | 101 / 14.0 / 43% |
| gpui-kit | 1 | 388 | 379 | 6.01 | 102 / 14.0 / 41% | 102 / 14.1 / 41% | 102 / 14.1 / 41% | 91 / 14.2 / 58% |
| qt | 1 | 453 | 205 | 5.57 | 89 / 14.2 / 60% | 88 / 14.3 / 64% | 141 / 9.6 / 4% | 85 / 14.2 / 70% |


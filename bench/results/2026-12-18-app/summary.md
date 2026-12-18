Medians across runs. Frame interval p95 in ms; jank = share of frames over 1.5× vsync.

### normal

| prototype | runs | first frame ms | RSS MB | CPU s | scroll fps / p95 / jank | fling fps / p95 / jank | jumps fps / p95 / jank | search fps / p95 / jank |
|---|---|---|---|---|---|---|---|---|
| app | 3 | 656 | 133 | 5.79 | 144 / 7.0 / 0% | 144 / 7.2 / 0% | 144 / 7.2 / 0% | 144 / 7.0 / 0% |
| gpui | 3 | 247 | 122 | 3.75 | 144 / 7.0 / 0% | 144 / 7.0 / 0% | 144 / 7.0 / 0% | 144 / 7.0 / 0% |

### throttled

| prototype | runs | first frame ms | RSS MB | CPU s | scroll fps / p95 / jank | fling fps / p95 / jank | jumps fps / p95 / jank | search fps / p95 / jank |
|---|---|---|---|---|---|---|---|---|
| app | 3 | 920 | 138 | 8.55 | 143 / 8.0 / 1% | 143 / 7.2 / 0% | 139 / 9.5 / 4% | 143 / 7.2 / 1% |
| gpui | 3 | 452 | 120 | 5.15 | 143 / 7.5 / 0% | 142 / 7.7 / 1% | 141 / 7.0 / 1% | 143 / 7.4 / 1% |


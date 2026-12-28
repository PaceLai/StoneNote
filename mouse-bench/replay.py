"""Replay the five MouseBench recordings without endpoint correction."""
import csv
from math import dist, hypot
from pathlib import Path
from statistics import mean

ROOT = Path(__file__).resolve().parents[1] / "out/MouseBench/records"
IDS = ["130654-2155267", "130704-7406594", "130724-8545823",
       "130811-8256844", "130816-3590705"]
GAIN = 1.3125


def bends(path, span):
    # Interpolate by traveled distance, keeping corners and reversals.
    points = [path[0]]
    length = 0
    for a, b in zip(path, path[1:]):
        step = dist(a, b)
        while len(points) <= length + step:
            t = (len(points) - length) / step
            points.append(tuple(x + t*(y-x) for x, y in zip(a, b)))
        length += step
    return mean(dist(b, ((a[0]+c[0])/2, (a[1]+c[1])/2))
                for a, b, c in zip(points, points[span:], points[2*span:]))


def replay(name):
    with (ROOT / ('20261228-' + name + '.csv')).open() as f:
        rows = list(csv.DictReader(f))
    assert all((r['speed'], r['acceleration'], r['errors']) == ('8','0','0') for r in rows)
    a, raw = [[(int(r['x_or_dx']), int(r['y_or_dy'])) for r in rows
               if r['stream'] == key] for key in ('cursor', 'raw')]
    b = [a[0]]
    x = y = 0
    for dx, dy in raw:
        x += dx
        y += dy
        b.append((a[0][0] + GAIN*x, a[0][1] + GAIN*y))
    gain = ((a[-1][0]-a[0][0])*x + (a[-1][1]-a[0][1])*y)/(x*x+y*y)
    duration = max(float(r['elapsed_us']) for r in rows)/1e6
    print(name, len(a), len(raw), round(len(raw)/duration), round(gain,5),
          round(dist(a[-1], b[-1]),2), round(mean(hypot(*d)==1 for d in raw),3))
    for span in (3, 8, 16):
        u,v = bends(a, span), bends(b, span)
        print('  ', span, round(u,3), round(v,3), round(100*(v/u-1),1))


if __name__ == '__main__':
    for name in IDS:
        replay(name)

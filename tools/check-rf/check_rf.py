# /// script
# dependencies = ["scikit-rf==2.2.0", "numpy"]
# ///
"""Hikidashiの`calc::evaluate`のRF計算をscikit-rfと突き合わせる(K64).

`./run.sh`から動かす(rfdumpのビルドも行う). ケースを足すときは, 下の`gamma_cases`などの表に1行足す.
"""
import json, os, re, subprocess, sys
import numpy as np
import skrf as rf, warnings
warnings.simplefilter('ignore')
from skrf.media import DefinedGammaZ0
import skrf.tlineFunctions as tf

EXE = os.environ["RFDUMP"]
PRE = {"T": 1e12, "G": 1e9, "M": 1e6, "k": 1e3, "": 1, "m": 1e-3, "µ": 1e-6, "u": 1e-6, "n": 1e-9, "p": 1e-12}
fails, oks = [], 0


def run(inputs):
    out = subprocess.run([EXE], input="\n".join(inputs) + "\n", capture_output=True, text=True, check=True).stdout
    return {d["in"]: d["rows"] for d in map(json.loads, out.splitlines())}


def si(s, unit):
    """`10 mS`→0.01. 単位は省ける."""
    s = s.strip()
    if unit and s.endswith(unit):
        s = s[: -len(unit)].strip()
    m = re.fullmatch(r"([-+]?[\d.]+(?:e[-+]?\d+)?)\s*([TGMkmµunp]?)", s)
    return float(m.group(1)) * PRE[m.group(2)]


def cx(s, unit=""):
    """`50 + j50 Ω`, `10 mS - j10 mS`, `-j0.4`, `0.4472 ∠ 63.43°`を複素数に."""
    s = s.replace("Γ = ", "").replace("Z = ", "").replace("Y = ", "").strip()
    if s.startswith("∞"):
        return complex(np.inf)
    if "∠" in s:
        m, a = s.split("∠")
        return float(m) * np.exp(1j * np.deg2rad(float(a.strip().rstrip("°"))))
    # Zは単位が最後に1つ(`50 + j50 kΩ`), Yは項ごと
    pm = re.search(r"([TGMkmµunp]?)Ω$", s)
    mult = 1
    if pm:
        mult = PRE[pm.group(1)]
        s = s[: pm.start()].strip()
    parts = re.split(r"\s+(?=[+-]\s)", s)
    v = 0j
    for p in parts:
        p = p.replace(" ", "")
        sign = -1 if p.startswith("-") else 1
        p = p.lstrip("+-")
        if p.startswith("j"):
            v += sign * 1j * si(p[1:], unit)
        else:
            v += sign * si(p, unit)
    return v * mult


def near(a, b, rel=6e-4, abs_=6e-4):
    if np.isinf(a) or np.isinf(b):
        return a == b
    return abs(a - b) <= max(rel * abs(b), abs_)


def check(case, what, got, exp, rel=6e-4, abs_=6e-4):
    global oks
    # skrfは開放と短絡で小さな値を足すので, ∞は「とても大きい」と比べる
    if got is not None and np.isinf(abs(got)) and abs(exp) > 1e8:
        oks += 1
        return
    if got is None:
        fails.append(f"{case!r}: {what}: 行がない (期待 {exp})")
    elif not near(got, exp, rel, abs_):
        fails.append(f"{case!r}: {what}: Hikidashi {got} / skrf {exp}")
    else:
        oks += 1


def find(rows, note_prefix, nth=0):
    hits = [r for r in rows if r["n"].startswith(note_prefix)]
    return hits[nth] if len(hits) > nth else None


def num(s):
    s = s.split()[0]
    return np.inf if s == "∞" else float(s)


def one_port(gamma, z0, f=1e9):
    return rf.Network(frequency=rf.Frequency(f, f, 1, unit="Hz"), s=np.array([[[complex(np.ravel(gamma)[0])]]]), z0=z0)


def check_gamma_rows(case, rows, g, z0, f=None):
    """複素ΓとZ, Y, VSWR, RL, 等価回路の行を確かめる."""
    n = one_port(g, z0, f or 1e9)
    r = find(rows, "Reflection coefficient (rectangular)")
    check(case, "Γ(直交)", r and cx(r["v"]), g, abs_=6e-4)
    r = find(rows, "Reflection coefficient (magnitude")
    if r:
        gp = cx(r["v"])
        check(case, "|Γ|(極)", abs(gp), abs(g))
        check(case, "∠Γ(度)", np.angle(gp, deg=True) % 360, np.angle(g, deg=True) % 360, abs_=0.06)
    else:
        check(case, "Γ(極)", None, g)
    r = find(rows, "VSWR")
    check(case, "VSWR", r and num(r["v"]), float(n.s_vswr[0, 0, 0]))
    r = find(rows, "Return loss")
    check(case, "RL", r and num(r["v"]), -float(n.s_db[0, 0, 0]), abs_=0.006)
    return n


def check_zy(case, rows, z, z0, f=None, z_shown=True, y_shown=True):
    n = one_port(tf.zl_2_Gamma0(z0, z), z0, f or 1e9)
    if z_shown:
        r = find(rows, "Impedance")
        check(case, "Z", r and cx(r["c"]), complex(n.z[0, 0, 0]))
    if y_shown:
        r = find(rows, "Admittance")
        check(case, "Y", r and cx(r["c"], "S"), complex(n.y[0, 0, 0]))
    if f:
        w = 2 * np.pi * f
        zz, yy = complex(n.z[0, 0, 0]), complex(n.y[0, 0, 0])
        r = find(rows, "Series equivalent")
        if r:
            ps = r["v"].split(" + ")
            check(case, "直列のR", si(ps[0], "Ω") if ps[0].endswith("Ω") else 0.0, zz.real)
            x = [p for p in ps if p.endswith(("H", "F"))]
            if x:
                v = x[0]
                xs = w * si(v, "H") if v.endswith("H") else -1 / (w * si(v, "F"))
                check(case, "直列のX", xs, zz.imag)
        r = find(rows, "Parallel equivalent")
        if r:
            ps = r["v"].split(" ∥ ")
            if ps[0].endswith("Ω"):
                check(case, "並列のR", si(ps[0], "Ω"), 1 / yy.real)
            x = [p for p in ps if p.endswith(("H", "F"))]
            if x:
                v = x[0]
                b = -1 / (w * si(v, "H")) if v.endswith("H") else w * si(v, "F")
                check(case, "並列のB", b, yy.imag)


# 1. 複素Γの入力: gamma a+jb / 極形式 / 2つの数 / z0 / @f
gamma_cases = {
    "gamma 0.2+j0.4": (0.2 + 0.4j, 50, None),
    "gamma 0.2-j0.4": (0.2 - 0.4j, 50, None),
    "gamma -0.5+j0.3": (-0.5 + 0.3j, 50, None),
    "gamma -0.3-j0.6": (-0.3 - 0.6j, 50, None),
    "gamma 0.4472<63.43": (0.4472 * np.exp(1j * np.deg2rad(63.43)), 50, None),
    "gamma 0.7∠-135°": (0.7 * np.exp(-1j * np.deg2rad(135)), 50, None),
    "gamma 0.5<170deg": (0.5 * np.exp(1j * np.deg2rad(170)), 50, None),
    "gamma 0.3 -0.4": (0.3 - 0.4j, 50, None),
    "gamma 0.3,0.4": (0.3 + 0.4j, 50, None),
    "Γ 0.1+j0.1": (0.1 + 0.1j, 50, None),
    "g 0.6+j0": (0.6 + 0j, 50, None),
    "gamma j0.5": (0.5j, 50, None),
    "gamma -j0.99": (-0.99j, 50, None),
    "gamma 0.2+j0.4 z0=75": (0.2 + 0.4j, 75, None),
    "z0=100 gamma 0.5<-90": (0.5 * np.exp(-1j * np.pi / 2), 100, None),
    "gamma 0.2+j0.4@2.4G": (0.2 + 0.4j, 50, 2.4e9),
    "gamma 0.5<-60@900M": (0.5 * np.exp(-1j * np.deg2rad(60)), 50, 900e6),
    "gamma 0.3-j0.2 z0=75 @5.8GHz": (0.3 - 0.2j, 75, 5.8e9),
    "gamma 1.2<30": (1.2 * np.exp(1j * np.deg2rad(30)), 50, None),
    "gamma 1+j1": (1 + 1j, 50, None),
    "gamma -1.5 0": (-1.5 + 0j, 50, None),
    "gamma 1 0": (1 + 0j, 50, None),
    "gamma -1 0": (-1 + 0j, 50, None),
    "gamma 0+j1": (1j, 50, None),
    "gamma 0 0": (0j, 50, None),
}

# 2. 複素インピーダンス, アドミタンス, 素子. 値はZ(skrfのmediaで作る)
def z_of(net):
    return complex(net.z[0, 0, 0])

def media(f, z0=50):
    return DefinedGammaZ0(frequency=rf.Frequency(f, f, 1, unit="Hz"), z0=z0)

f2 = 2e9
m2 = media(f2)
net_cases = {
    # 入力: (Z, z0, f, Zの行が出るか, Yの行が出るか)
    "50+j50": (50 + 50j, 50, None, False, True),
    "25-j30": (25 - 30j, 50, None, False, True),
    "25-j30 z0=75": (25 - 30j, 75, None, False, True),
    "10+j0.5": (10 + 0.5j, 50, None, False, True),
    "1k-j200": (1000 - 200j, 50, None, False, True),
    "-10+j20": (-10 + 20j, 50, None, False, True),
    "10mS-j10mS": (1 / (0.01 - 0.01j), 50, None, True, False),
    "y 0.02+j0.01": (1 / (0.02 + 0.01j), 50, None, True, False),
    "50+j50@2G": (50 + 50j, 50, f2, False, True),
    "50+3.979nH@2G": (z_of(m2.resistor(50) ** m2.inductor(3.979e-9) ** m2.short()), 50, f2, True, True),
    "20+1pF@2G": (z_of(m2.resistor(20) ** m2.capacitor(1e-12) ** m2.short()), 50, f2, True, True),
    "100||7.958nH@2G": (z_of(m2.shunt(m2.inductor(7.958e-9) ** m2.short()) ** m2.resistor(100) ** m2.short()), 50, f2, True, True),
    "200||0.5pF@2G": (z_of(m2.shunt(m2.capacitor(0.5e-12) ** m2.short()) ** m2.resistor(200) ** m2.short()), 50, f2, True, True),
    "30+2nH||1pF@2G": (z_of(m2.shunt(m2.capacitor(1e-12) ** m2.short()) ** m2.resistor(30) ** m2.inductor(2e-9) ** m2.short()), 50, f2, True, True),
    "75+j10 z0=75": (75 + 10j, 75, None, False, True),
    "-50+j100": (-50 + 100j, 50, None, False, True),
    "j50@1G": (50j, 50, 1e9, False, True),
}

# 3. 大きさだけ: vswr, rl, gamma (VSWR, RL, |Γ|, 反射電力, ミスマッチロス)
scalar_cases = ["gamma 1.2", "gamma 1", "gamma 0", "vswr 1", "rl 0", "Γ 0.2", "|Γ| 0.5", "vswr 1.5", "vswr 3", "vswr 1.01", "rl 20", "rl 6", "return loss 10", "rl -14", "gamma 0.2", "gamma 0.9", "g 0.05", "γ 0.3", "|γ| 0.3", "vswr=2", "rl 10dB"]

# 4. 損失を通す: vswr 3 il 1dB
il_cases = {"vswr 3 il 1dB": ("vswr", 3, 1), "rl 10 il 2": ("rl", 10, 2), "gamma 0.5 il 0.5db": ("g", 0.5, 0.5)}

# 5. ほか(リアクタンス, 共振, dBm)
misc_cases = ["10nH@2.4GHz", "1pF@2.4GHz", "10nH 1pF", "10nH 2.4G", "1pF 2.4G", "10dBm", "-30 dBm", "20dBm z0=75", "1W", "3dBW"]

# Γで1つの数の書き方
extra = ["gamma 1+j1", "gamma 1.2", "0+j0", "0mS", "j50||-j50", "gamma -1 0", "gamma 1 il 1"]

res = run(list(gamma_cases) + list(net_cases) + scalar_cases + list(il_cases) + misc_cases + extra)

for case, (g, z0, f) in gamma_cases.items():
    rows = res[case]
    if rows is None:
        fails.append(f"{case!r}: 結果なし")
        continue
    check_gamma_rows(case, rows, g, z0, f)
    if abs(1 - g) > 1e-6:
        check_zy(case, rows, complex(np.ravel(tf.Gamma0_2_zl(z0, g))[0]), z0, f)

for case, (z, z0, f, zs, ys) in net_cases.items():
    rows = res[case]
    if rows is None:
        fails.append(f"{case!r}: 結果なし")
        continue
    g = complex(np.ravel(tf.zl_2_Gamma0(z0, z))[0])
    check_gamma_rows(case, rows, g, z0, f)
    check_zy(case, rows, z, z0, f, zs, ys)

for case in scalar_cases:
    rows = res[case]
    if rows is None:
        fails.append(f"{case!r}: 結果なし")
        continue
    v = float(re.findall(r"[-\d.]+", case)[-1])
    if case.startswith("vswr"):
        g = (v - 1) / (v + 1)  # skrfの逆: Gamma0_2_swr(g)=vで確かめる
        check(case, "skrfでVSWRに戻る", float(np.ravel(tf.Gamma0_2_swr(g))[0]), v)
    elif case.startswith(("rl", "return")):
        g = 10 ** (-abs(v) / 20)
    else:
        g = v
    n = one_port(g, 50)
    get = lambda note: next((num(r["v"]) for r in rows if r["n"].split(" · ")[0] == note), None)
    if not case.startswith("vswr"):
        check(case, "VSWR", get("VSWR"), float(n.s_vswr[0, 0, 0]))
    if not case.startswith(("rl", "return")):
        check(case, "RL", get("Return loss"), -float(n.s_db[0, 0, 0]), abs_=0.006)
    if not case.startswith(("gamma", "g ", "γ", "|γ|", "Γ", "|Γ|")):
        check(case, "|Γ|", get("|Γ| reflection coefficient"), float(n.s_mag[0, 0, 0]), abs_=6e-4)
    check(case, "反射電力%", get("Reflected power"), 100 * float(n.s_mag[0, 0, 0]) ** 2, abs_=0.006)
    # ミスマッチロス = 整合した源から見た 1-|Γ|^2 (skrfの2ポートのS21で: 整合源→負荷へ届く電力)
    gm = float(n.s_mag[0, 0, 0])
    if gm > 1:
        if get("Mismatch loss") is not None:
            fails.append(f"{case!r}: |Γ|>1なのにミスマッチロスが出ている")
    else:
        with np.errstate(divide="ignore"):
            check(case, "ミスマッチロス", get("Mismatch loss"), -10 * np.log10(1 - gm**2))

for case, (kind, v, il) in il_cases.items():
    rows = res[case]
    g = (v - 1) / (v + 1) if kind == "vswr" else 10 ** (-v / 20) if kind == "rl" else v
    m = media(1e9)
    nin = m.attenuator(-il, db=True) ** m.load(g)
    get = lambda pre: next((float(r["v"].split()[0]) for r in rows if r["n"].startswith(pre)), None)
    check(case, "入力のVSWR", get("VSWR at input"), float(nin.s_vswr[0, 0, 0]))
    check(case, "入力のRL", get("Return loss at input"), -float(nin.s_db[0, 0, 0]), abs_=0.006)
    check(case, "入力の|Γ|", get("|Γ| at input"), float(nin.s_mag[0, 0, 0]), abs_=6e-4)

# ほかは式で
def first(case):
    return res[case][0]["v"]
check("10nH@2.4GHz", "XL", si(first("10nH@2.4GHz"), "Ω"), 2 * np.pi * 2.4e9 * 10e-9)
check("1pF@2.4GHz", "XC", si(first("1pF@2.4GHz"), "Ω"), 1 / (2 * np.pi * 2.4e9 * 1e-12))
check("10nH 1pF", "f0", si(first("10nH 1pF"), "Hz"), 1 / (2 * np.pi * np.sqrt(10e-9 * 1e-12)))
check("10nH 2.4G", "C", si(first("10nH 2.4G"), "F"), 1 / ((2 * np.pi * 2.4e9) ** 2 * 10e-9))
check("1pF 2.4G", "L", si(first("1pF 2.4G"), "H"), 1 / ((2 * np.pi * 2.4e9) ** 2 * 1e-12))
for case, dbm, z0 in [("10dBm", 10, 50), ("-30 dBm", -30, 50), ("20dBm z0=75", 20, 75)]:
    w = 10 ** (dbm / 10) / 1000
    check(case, "W", si(res[case][0]["v"], "W"), w)
    check(case, "Vpeak", si(res[case][1]["v"], "V"), np.sqrt(2 * w * z0))
check("1W", "dBm", float(first("1W").split()[0]), 30, abs_=0.006)
check("3dBW", "dBm", float(res["3dBW"][1]["v"].split()[0]), 33, abs_=0.006)

print(f"OK {oks} / NG {len(fails)}")
for f in fails:
    print("NG", f)
print("\n--- 境目の入力(目で見る) ---")
for case in extra:
    print(case, "→", None if res[case] is None else [r["v"] for r in res[case]])

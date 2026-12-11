#!/usr/bin/env python3
"""テスト用ガラスカタログ tests/glass/*.AGF を refractiveindex.info のデータベース（CC0）から作る。

    git clone --depth 1 https://github.com/polyanskiy/refractiveindex.info-database ri
    python3 scripts/make_test_glass.py ri

基準の光学系（tests/refs）が使うガラスだけを、分散式（Sellmeier、AGF の式 2）・温度係数・波長範囲で書く。
"""
import os, sys, yaml

GLASSES = {'SCHOTT': ['N-SK16', 'F2', 'N-BK7', 'N-LAK9'], 'OHARA': ['S-FSL5']}
OUT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'tests', 'glass')


# ΔPgF の元データと分散式から求めた値の差がこれを超えたら、分散式の値を使う（元データの桁の誤り・θgF を書いたものがある）
DPGF_TOL = 0.003


# メーカーごとの ΔPgF の正常線 θgF = a − b vd（SCHOTT は K7・F2、OHARA は NSL7・PBM2 で引いたもの）
NORMAL_LINE = {'SCHOTT': (0.6438, 0.001682), 'OHARA': (0.6415, 0.001618)}


def dpgf_from(c, vd, cat='SCHOTT'):
    """Sellmeier の係数 c（B1 C1 B2 C2 B3 C3）から ΔPgF = θgF − (a − b vd)（cat の正常線）"""
    a, b = NORMAL_LINE[cat]
    def n(um):
        l2 = um * um
        return (1 + sum(c[2 * i] * l2 / (l2 - c[2 * i + 1]) for i in range(3))) ** 0.5
    ng, nf, nc = n(0.4358343), n(0.4861327), n(0.6562725)
    return (ng - nf) / (nf - nc) - (a - b * vd)


def ed_line(pr, c, name='', cat='SCHOTT'):
    """性質の行 ED（熱膨張係数 −30〜70 °C と 20〜300 °C [10⁻⁶/K]、比重 [g/cm³]、ΔPgF）。比重か −30〜70 °C の熱膨張係数が
    無ければ書かない（読む側は ED の無いガラスを「値なし」にする）。ΔPgF は分散式から求めた値と照合し、無いか
    DPGF_TOL より違えば分散式の値にする"""
    te = {t.get('temperature_range'): float(t['value']) for t in pr.get('thermal_expansion', [])}
    dens = pr.get('density')
    if not dens or '243 343' not in te:
        return []
    rho = float(dens[0]['value']) / 1000.0
    calc = dpgf_from(c, float(pr['Vd']), cat)
    dp = pr.get('dPgF')
    if dp is None or abs(float(dp) - calc) > DPGF_TOL:
        print('%s: dPgF %s -> %.4f (from the dispersion formula)' % (name, dp, calc), file=sys.stderr)
        dp = calc
    return ['ED %.2f %.2f %.4f %.4f 0' % (te['243 343'] * 1e6, te.get('293 573', 0.0) * 1e6, rho, float(dp))]


def entry(path, name, props=False, cat='SCHOTT'):
    y = yaml.safe_load(open(path, encoding='utf-8'))
    f = [d for d in y['DATA'] if d['type'] == 'formula 2']
    if not f:
        raise SystemExit('%s: Sellmeier (formula 2) がない' % path)
    c = [float(v) for v in f[0]['coefficients'].split()]
    if c[0] != 0:
        raise SystemExit('%s: 定数項がある' % path)
    lo, hi = (float(v) for v in f[0]['wavelength_range'].split())
    pr = y['PROPERTIES']
    td = ([float(v) for v in pr['thermal_dispersion'][0]['coefficients'].split()]
          if 'thermal_dispersion' in pr else [0.0] * 6)
    tref = y.get('CONDITIONS', {}).get('temperature', 293) - 273.0
    nd, vd = pr['nd'], pr['Vd']
    code = pr.get('glass_code', 0)
    return (['NM %s 2 %s %.5f %.2f 0 1' % (name, code, nd, vd)]
            + (ed_line(pr, c[1:7], name, cat) if props else [])
            + ['CD ' + ' '.join('%.9E' % v for v in c[1:7]) + ' 0.0 0.0',
               'TD ' + ' '.join('%.6E' % v for v in td) + ' %.1f' % tref,
               'LD %.5E %.5E' % (lo, hi)])


def main(ri):
    os.makedirs(OUT, exist_ok=True)
    for cat, names in GLASSES.items():
        lines = ['CC lensbench test catalog: %s glasses from the refractiveindex.info database (CC0 1.0),' % cat,
                 'CC https://github.com/polyanskiy/refractiveindex.info-database (database/data/specs/%s/optical)' % cat.lower()]
        for n in names:
            lines += entry(os.path.join(ri, 'database', 'data', 'specs', cat.lower(), 'optical', n + '.yml'), n)
        with open(os.path.join(OUT, cat + '.AGF'), 'w', encoding='ascii', newline='\r\n') as f:
            f.write('\n'.join(lines) + '\n')
        print('wrote', os.path.join(OUT, cat + '.AGF'))


if __name__ == '__main__':
    main(sys.argv[1])

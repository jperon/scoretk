#!/usr/bin/env python3
"""Lecteur minimal TrueType (glyf) en bibliothèque standard."""

import struct


def tables(buf):
    n = struct.unpack_from(">H", buf, 4)[0]
    out = {}
    for i in range(n):
        off = 12 + 16 * i
        tag = buf[off:off + 4].decode("latin-1")
        out[tag] = (struct.unpack_from(">I", buf, off + 8)[0],
                    struct.unpack_from(">I", buf, off + 12)[0])
    return out


def upem(buf):
    t = tables(buf)
    off = t["head"][0]
    return struct.unpack_from(">H", buf, off + 18)[0]


def num_glyphs(buf):
    t = tables(buf)
    off = t["maxp"][0]
    return struct.unpack_from(">H", buf, off + 4)[0]


def loca_format(buf):
    t = tables(buf)
    off = t["head"][0]
    return struct.unpack_from(">h", buf, off + 50)[0]


def cmap(buf):
    t = tables(buf)
    off = t["cmap"][0]
    nsub = struct.unpack_from(">H", buf, off + 2)[0]
    result = {}
    for i in range(nsub):
        platform = struct.unpack_from(">H", buf, off + 4 + i * 8)[0]
        encoding = struct.unpack_from(">H", buf, off + 6 + i * 8)[0]
        soff = struct.unpack_from(">I", buf, off + 8 + i * 8)[0]
        sub = off + soff
        fmt = struct.unpack_from(">H", buf, sub)[0]
        if fmt == 4:
            seg_count = struct.unpack_from(">H", buf, sub + 6)[0] // 2
            end_codes = list(struct.unpack_from(">%dH" % seg_count, buf, sub + 14))
            start_off = sub + 14 + seg_count * 2 + 2
            start_codes = list(struct.unpack_from(">%dH" % seg_count, buf, start_off))
            delta_off = start_off + seg_count * 2
            deltas = list(struct.unpack_from(">%dh" % seg_count, buf, delta_off))
            range_off = delta_off + seg_count * 2
            ranges = list(struct.unpack_from(">%dH" % seg_count, buf, range_off))
            for j in range(seg_count):
                for cp in range(start_codes[j], end_codes[j] + 1):
                    if ranges[j] == 0:
                        gid = (cp + deltas[j]) & 0xFFFF
                    else:
                        addr = range_off + j * 2 + ranges[j] + 2 * (cp - start_codes[j])
                        gid = struct.unpack_from(">H", buf, addr)[0]
                        if gid != 0:
                            gid = (gid + deltas[j]) & 0xFFFF
                    if gid != 0:
                        result[cp] = gid
        elif fmt == 12:
            ngroups = struct.unpack_from(">I", buf, sub + 12)[0]
            for g in range(ngroups):
                so = sub + 16 + g * 12
                start_cp = struct.unpack_from(">I", buf, so)[0]
                end_cp = struct.unpack_from(">I", buf, so + 4)[0]
                start_gid = struct.unpack_from(">I", buf, so + 8)[0]
                for cp in range(start_cp, end_cp + 1):
                    result[cp] = start_gid + (cp - start_cp)
    return result


def glyph_offset(buf, gid):
    t = tables(buf)
    head_off = t["head"][0]
    loca_off = t["loca"][0]
    glyf_off = t["glyf"][0]
    fmt = struct.unpack_from(">h", buf, head_off + 50)[0]
    if fmt == 0:
        off = struct.unpack_from(">H", buf, loca_off + gid * 2)[0] * 2
        noff = struct.unpack_from(">H", buf, loca_off + (gid + 1) * 2)[0] * 2
    else:
        off = struct.unpack_from(">I", buf, loca_off + gid * 4)[0]
        noff = struct.unpack_from(">I", buf, loca_off + (gid + 1) * 4)[0]
    return glyf_off + off, glyf_off + noff


def _read_points(buf, n, off):
    # returns list of (x,y,oncurve), new offset
    flags = []
    i = 0
    while len(flags) < n:
        f = buf[off]
        off += 1
        repeat = 0
        if f & 0x08:
            repeat = buf[off]
            off += 1
        flags.append(f)
        for _ in range(repeat):
            flags.append(f)
    # x coords
    xs = [0] * n
    x = 0
    for i in range(n):
        f = flags[i]
        if f & 0x02:
            dx = buf[off]
            off += 1
            if not (f & 0x10):
                dx = -dx
        elif f & 0x10:
            dx = 0
        else:
            dx = struct.unpack_from(">h", buf, off)[0]
            off += 2
        x += dx
        xs[i] = x
    ys = [0] * n
    y = 0
    for i in range(n):
        f = flags[i]
        if f & 0x04:
            dy = buf[off]
            off += 1
            if not (f & 0x20):
                dy = -dy
        elif f & 0x20:
            dy = 0
        else:
            dy = struct.unpack_from(">h", buf, off)[0]
            off += 2
        y += dy
        ys[i] = y
    oncurve = [(f & 0x01) != 0 for f in flags]
    pts = [(xs[i], ys[i], oncurve[i]) for i in range(n)]
    return pts, off


def _simple_contours(buf, start):
    num_contours = struct.unpack_from(">h", buf, start)[0]
    off = start + 10
    end_pts = list(struct.unpack_from(">%dH" % num_contours, buf, off))
    off += num_contours * 2
    instr_len = struct.unpack_from(">H", buf, off)[0]
    off += 2
    off += instr_len
    npts = (end_pts[-1] + 1) if num_contours > 0 else 0
    all_pts, _ = _read_points(buf, npts, off)
    contours = []
    prev = -1
    for ep in end_pts:
        contours.append(all_pts[prev + 1:ep + 1])
        prev = ep
    return contours


def _composite_contours(buf, gid, start, visited):
    # returns list of contours (points) in font units
    if gid in visited:
        return []
    visited = visited | {gid}
    off = start + 10
    contours = []
    while True:
        flags = struct.unpack_from(">H", buf, off)[0]
        comp_gid = struct.unpack_from(">H", buf, off + 2)[0]
        off += 4
        # args
        if flags & 0x0001:  # ARG_1_AND_2_ARE_WORDS
            arg1 = struct.unpack_from(">h", buf, off)[0]
            arg2 = struct.unpack_from(">h", buf, off + 2)[0]
            off += 4
        else:
            arg1 = struct.unpack_from(">b", buf, off)[0]
            arg2 = struct.unpack_from(">b", buf, off + 1)[0]
            off += 2
        # transform
        if flags & 0x0008:  # WE_HAVE_A_SCALE
            sc = struct.unpack_from(">h", buf, off)[0] / 16384.0
            off += 2
            sx = sy = sc
        elif flags & 0x0040:  # WE_HAVE_AN_X_AND_Y_SCALE
            sx = struct.unpack_from(">h", buf, off)[0] / 16384.0
            sy = struct.unpack_from(">h", buf, off + 2)[0] / 16384.0
            off += 4
        elif flags & 0x0080:  # WE_HAVE_A_TWO_BY_TWO
            sx = struct.unpack_from(">h", buf, off)[0] / 16384.0
            sy = struct.unpack_from(">h", buf, off + 4)[0] / 16384.0
            # ignore other two
            off += 8
        else:
            sx = sy = 1.0
        # args are xy offsets if ARGS_ARE_XY_VALUES
        if flags & 0x0002:
            tx, ty = arg1, arg2
        else:
            tx, ty = 0, 0
        # recurse
        sub_start, _ = glyph_offset(buf, comp_gid)
        sub_contours = get_contours(buf, comp_gid, visited)
        for cont in sub_contours:
            new_cont = []
            for (x, y, on) in cont:
                nx = x * sx + tx
                ny = y * sy + ty
                new_cont.append((nx, ny, on))
            contours.append(new_cont)
        if not (flags & 0x0020):  # MORE_COMPONENTS
            break
    return contours


def get_contours(buf, gid, visited=frozenset()):
    start, end = glyph_offset(buf, gid)
    if start == end:
        return []
    num_contours = struct.unpack_from(">h", buf, start)[0]
    if num_contours >= 0:
        return _simple_contours(buf, start)
    else:
        return _composite_contours(buf, gid, start, visited)


def parse_glyph(buf, gid):
    start, end = glyph_offset(buf, gid)
    if start == end:
        return None
    num_contours = struct.unpack_from(">h", buf, start)[0]
    x_min = struct.unpack_from(">h", buf, start + 2)[0]
    y_min = struct.unpack_from(">h", buf, start + 4)[0]
    x_max = struct.unpack_from(">h", buf, start + 6)[0]
    y_max = struct.unpack_from(">h", buf, start + 8)[0]
    bbox = (x_min, y_min, x_max, y_max)
    contours = get_contours(buf, gid)
    # advance
    t = tables(buf)
    hmtx_off = t["hmtx"][0]
    hhea_off = t["hhea"][0]
    num_metrics = struct.unpack_from(">H", buf, hhea_off + 34)[0]
    if gid < num_metrics:
        advance = struct.unpack_from(">H", buf, hmtx_off + gid * 4)[0]
    else:
        advance = struct.unpack_from(">H", buf, hmtx_off + (num_metrics - 1) * 4)[0]
    return ("simple", contours, advance, bbox)


def contours_to_edges(contours_pts, scale):
    # returns list of edge strings
    edges = []
    for contour in contours_pts:
        if not contour:
            continue
        # find start on-curve
        start_idx = None
        for i, (_, _, on) in enumerate(contour):
            if on:
                start_idx = i
                break
        if start_idx is None:
            start_idx = 0
        pts = contour[start_idx:] + contour[:start_idx]
        # ensure first on curve
        # start point
        sx, sy, _ = pts[0]
        if not pts[0][2]:
            # midpoint between last and first
            lx, ly, _ = pts[-1]
            sx = (lx + pts[0][0]) // 2
            sy = (ly + pts[0][1]) // 2
        # We'll work with actual on-curve start; if first off, handle via loop. Use standard:
        # Build list of (x,y,oncurve) starting at an oncurve point.
        # Find first oncurve index
        first_on = None
        for i, p in enumerate(pts):
            if p[2]:
                first_on = i
                break
        if first_on is not None and first_on != 0:
            pts = pts[first_on:] + pts[:first_on]
        # if none oncurve, treat all as oncurve? rare
        # Now generate
        # start
        if not pts[0][2]:
            # all off-curve: start at midpoint between last and first
            lx, ly, _ = pts[-1]
            fx = (lx + pts[0][0]) / 2.0
            fy = (ly + pts[0][1]) / 2.0
        else:
            fx, fy, _ = pts[0]
        cx = round(fx * scale)
        cy = round(fy * scale)
        edges.append("    Edge::Move(%d, %d)," % (cx, cy))
        CUR = [cx, cy]
        i = 1
        n = len(pts)
        # We need handle wrap; duplicate first at end if needed
        # Collect sequence with wrap
        seq = pts[1:] + [pts[0]]
        # But if pts[0] oncurve and last off, the closing segment uses pts[0] as endpoint.
        # Implement iterative:
        idx = 0
        cur_x, cur_y = fx, fy
        # We'll iterate over pts[1..] plus wrap
        i = 1
        while i <= n:
            # get point with wrap
            p = pts[i % n]
            if p[2]:
                # on-curve: line from current to p
                nx, ny = p[0], p[1]
                edges.append("    Edge::Line(%d, %d)," % (round(nx * scale) - CUR[0], round(ny * scale) - CUR[1]))
                CUR[0] = round(nx * scale)
                CUR[1] = round(ny * scale)
                cur_x, cur_y = nx, ny
                i += 1
            else:
                # off-curve control; endpoint is next on-curve or midpoint
                control = p
                i += 1
                if i < n:
                    nxt = pts[i]
                    if nxt[2]:
                        endp = nxt
                        i += 1
                    else:
                        endp = ((control[0] + nxt[0]) / 2.0, (control[1] + nxt[1]) / 2.0, False)
                        # don't consume nxt
                else:
                    # wrap
                    if pts[0][2]:
                        endp = pts[0]
                    else:
                        endp = ((control[0] + pts[0][0]) / 2.0, (control[1] + pts[0][1]) / 2.0, False)
                ex, ey = endp[0], endp[1]
                edges.append("    Edge::Quad(%d, %d, %d, %d)," % (
                    round(control[0] * scale) - CUR[0],
                    round(control[1] * scale) - CUR[1],
                    round(ex * scale) - CUR[0],
                    round(ey * scale) - CUR[1],
                ))
                CUR[0] = round(ex * scale)
                CUR[1] = round(ey * scale)
                cur_x, cur_y = ex, ey
        # end contour: if last point off-curve, close to start? Already handled by wrap? 
    return edges

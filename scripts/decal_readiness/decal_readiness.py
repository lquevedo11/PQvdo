#!/usr/bin/env python3
"""Experimental fixed-camera ROI texture readiness, not an automatic fidelity verdict."""
from __future__ import annotations
import argparse
import hashlib
import json
import math
from pathlib import Path
import numpy as np
from PIL import Image


def load_crop(root, path, roi):
    p = (root / path).resolve()
    if not p.is_relative_to(root.resolve()):
        raise ValueError('capture outside manifest directory')
    with Image.open(p) as im:
        if im.format != 'PNG' or im.n_frames != 1:
            raise ValueError('expected single-frame PNG')
        x,y,w,h=roi
        if min(x,y)<0 or min(w,h)<8 or x+w>im.width or y+h>im.height:
            raise ValueError('ROI outside image or too small')
        arr=np.asarray(im.convert('L').crop((x,y,x+w,y+h)),dtype=np.float64)
        return arr, im.size, hashlib.sha256(p.read_bytes()).hexdigest()


def edges(im):
    return np.concatenate((np.diff(im,axis=0).ravel(),np.diff(im,axis=1).ravel()))


def score(im, ref):
    g,h=edges(im),edges(ref)
    den=float(np.linalg.norm(h))
    if den<1e-9:
        raise ValueError('reference has no measurable edges')
    norm=float(np.linalg.norm(g))
    corr=float(np.dot(g,h)/(norm*den)) if norm>0 else 0.0
    return dict(edge_ratio=norm/den, edge_correlation=corr, mae=float(np.mean(np.abs(im-ref))))


def is_ready(row, limits):
    return (limits['min_edge_ratio'] <= row['edge_ratio'] <= limits['max_edge_ratio'] and
            row['edge_correlation'] >= limits['min_edge_corr'] and row['mae'] <= limits['max_mae'])


def event(rows, limits, consecutive, max_gap_ms):
    start=None; count=0; prev=None
    for r in rows:
        ok=is_ready(r,limits)
        if prev is not None and r['ms']-prev>max_gap_ms:
            start=None; count=0
        if ok:
            if count==0: start=r['ms']
            count+=1
            if count>=consecutive: return {'first_ms':start,'confirmed_ms':r['ms']}
        else: start=None; count=0
        prev=r['ms']
    return None


def stability(rows, limits, consecutive, max_gap_ms, readiness):
    if readiness is None:
        return {'status':'not_confirmed','losses':[], 'unknown_gap_ms':None}
    tail=[r for r in rows if r['ms']>=readiness['first_ms']]
    losses=[]; gap_ms=0.; observed_ready_ms=0.; observed_blur_ms=0.; first=None; last=None; count=0
    for i,r in enumerate(tail):
        t=r['ms']; ok=is_ready(r,limits)
        if last is not None:
            delta=t-last['ms']
            if delta>max_gap_ms:
                gap_ms+=delta
                if first is not None:
                    losses.append({'start_ms':first,'last_blurred_ms':last['ms'],'recovery_ms':None,'end_reason':'capture_gap','samples':count})
                first=None; count=0
            else:
                # Hold the previous sample until the next one; this is an interval estimate.
                if is_ready(last,limits): observed_ready_ms+=delta
                else: observed_blur_ms+=delta
        if not ok:
            if first is None: first=t; count=0
            count+=1
        elif first is not None:
            losses.append({'start_ms':first,'last_blurred_ms':last['ms'],'recovery_ms':t,'end_reason':'next_ready_sample','samples':count})
            first=None; count=0
        last=r
    if first is not None:
        losses.append({'start_ms':first,'last_blurred_ms':last['ms'],'recovery_ms':None,'end_reason':'capture_ended','samples':count})
    # Confirm the final contiguous ready segment independently, without treating gaps as clear intervals.
    final_count=0; start_final=None; next_time=None
    for r in reversed(tail):
        if not is_ready(r,limits) or (next_time is not None and next_time-r['ms']>max_gap_ms): break
        final_count+=1;start_final=r['ms'];next_time=r['ms']
    known=observed_ready_ms+observed_blur_ms
    status='stable_in_observed_samples' if not losses and gap_ms==0 and final_count>=consecutive else 'nitidity_lost_or_coverage_gap'
    return {'status':status,'losses':losses,'unknown_gap_ms':gap_ms,'estimated_blurred_ms':observed_blur_ms,'estimated_ready_fraction':observed_ready_ms/known if known else None,'final_contiguous_ready_ms':start_final if final_count>=consecutive else None, 'last_sample_ready':is_ready(tail[-1],limits)}


def analyze(root, data):
    # Metadata are declarations from operator, not proof of alignment or hardware.
    for key in ('scenario_id','settings_sha256','hardware_id','reference','roi','runs'):
        if key not in data: raise ValueError('missing '+key)
    if not data['scenario_id'] or not data['hardware_id'] or len(data['settings_sha256'])!=64:
        raise ValueError('invalid capture identity')
    roi=data['roi'];
    if len(roi)!=4 or any(type(v) is not int for v in roi): raise ValueError('invalid ROI')
    limits=dict(min_edge_ratio=.85,max_edge_ratio=1.2,min_edge_corr=.9,max_mae=8.)
    limits.update(data.get('limits',{}))
    if set(limits)!={'min_edge_ratio','max_edge_ratio','min_edge_corr','max_mae'} or any(not math.isfinite(v) for v in limits.values()) or not(0<limits['min_edge_ratio']<=limits['max_edge_ratio'] and -1<=limits['min_edge_corr']<=1 and limits['max_mae']>=0): raise ValueError('invalid limits')
    consecutive=data.get('consecutive',3); gap=data.get('max_gap_ms',250)
    if type(consecutive) is not int or consecutive<2 or not math.isfinite(gap) or gap<=0: raise ValueError('invalid confirmation window')
    ref, size, ref_sha=load_crop(root,data['reference'],roi)
    if float(np.linalg.norm(edges(ref)))<1e-9: raise ValueError('reference has no measurable edges')
    out={}
    if set(data['runs'])!={'reference','control','candidate'}: raise ValueError('three independent runs required')
    for role,run in data['runs'].items():
        if any(run.get(k)!=data[k] for k in ('scenario_id','settings_sha256','hardware_id')):
            raise ValueError('unmatched capture identity: '+role)
        rows=[]; prev=-1
        for row in run['samples']:
            ms=row['ms'];
            if not isinstance(ms,(int,float)) or not math.isfinite(ms) or ms<0 or ms<=prev: raise ValueError('unordered or invalid samples')
            im,dim,sha=load_crop(root,row['png'],roi)
            if dim!=size: raise ValueError('unequal screenshot dimensions')
            rows.append(dict(ms=ms,sha256=sha,**score(im,ref)));prev=ms
        if len(rows)<consecutive: raise ValueError('too few samples')
        readiness=event(rows,limits,consecutive,gap)
        out[role]={'samples':rows,'readiness':readiness,'stability':stability(rows,limits,consecutive,gap,readiness),'experiment':run.get('experiment',{})}
    r,c,b=[out[k]['readiness'] for k in ('reference','control','candidate')]
    status='manual_review_required'
    if not (r and c): status='invalid_reference_or_control'
    elif not b: status='candidate_not_ready_within_capture'
    elif any(out[k]['stability']['status']!='stable_in_observed_samples' for k in ('reference','control')):
        status='reference_or_control_unstable_review_all_runs'
    elif out['candidate']['stability']['status']!='stable_in_observed_samples': status='candidate_ready_but_lost_nitidity_or_coverage'
    else: status='candidate_ready_review_alignment'
    return dict(status=status, scenario_id=data['scenario_id'],settings_sha256=data['settings_sha256'],hardware_id=data['hardware_id'],roi=roi,reference_sha256=ref_sha,limits=limits,consecutive=consecutive,max_gap_ms=gap,runs=out,reference_repeat_spread_ms=abs(r['first_ms']-c['first_ms']) if r and c else None,candidate_delta_vs_reference_ms=b['first_ms']-r['first_ms'] if b and r and c else None,warning='Fixed camera, matching exposure/AA, same game state and time origin required. Noise/sharpening cannot substitute for matching reference edges. Review paired images manually; no automatic visual-grade or FPS claim.')


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('manifest',type=Path);p.add_argument('--out',type=Path,required=True);args=p.parse_args()
    result=analyze(args.manifest.parent,json.loads(args.manifest.read_text(encoding='utf-8')))
    args.out.write_text(json.dumps(result,indent=2,allow_nan=False),encoding='utf-8')
    print(result['status'])
if __name__=='__main__': main()

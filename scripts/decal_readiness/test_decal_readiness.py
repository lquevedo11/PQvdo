import unittest,tempfile
from pathlib import Path
from PIL import Image,ImageFilter
import numpy as np
from decal_readiness import analyze,score,event,stability

class Readiness(unittest.TestCase):
    def test_match_and_blur(self):
        r=np.tile(np.array([0,0,255,255]*8,dtype=float),(32,1))
        self.assertEqual(score(r,r)['edge_ratio'],1)
        wrong=np.fliplr(r)
        self.assertLess(score(wrong,r)['edge_correlation'],0.9)
    def test_gap_does_not_confirm(self):
        limits={'min_edge_ratio':.85,'max_edge_ratio':1.2,'min_edge_corr':.9,'max_mae':8}
        rows=[dict(ms=x,edge_ratio=1,edge_correlation=1,mae=0) for x in (0,100,400,500,600)]
        self.assertEqual(event(rows,limits,3,200),{'first_ms':400,'confirmed_ms':600})
    def test_later_blur_detected_and_recovery_measured(self):
        limits={'min_edge_ratio':.85,'max_edge_ratio':1.2,'min_edge_corr':.9,'max_mae':8}
        rows=[dict(ms=i*100,edge_ratio=1 if i<3 or i>=8 else .3,edge_correlation=1,mae=0) for i in range(12)]
        first=event(rows,limits,3,250)
        self.assertEqual(first['first_ms'],0)
        stable=stability(rows,limits,3,250,first)
        self.assertEqual(stable['losses'][0]['start_ms'],300)
        self.assertEqual(stable['losses'][0]['recovery_ms'],800)
        self.assertEqual(stable['estimated_blurred_ms'],500)
        self.assertEqual(stable['final_contiguous_ready_ms'],800)
    def test_capture_end_and_gap_remain_uncertain(self):
        limits={'min_edge_ratio':.85,'max_edge_ratio':1.2,'min_edge_corr':.9,'max_mae':8}
        rows=[dict(ms=t,edge_ratio=1 if t<300 else .2,edge_correlation=1,mae=0) for t in [0,100,200,300,400,900,1000]]
        stable=stability(rows,limits,3,250,event(rows,limits,3,250))
        self.assertEqual(stable['unknown_gap_ms'],500)
        self.assertEqual(stable['losses'][0]['end_reason'],'capture_gap')
        self.assertEqual(stable['losses'][1]['end_reason'],'capture_ended')
        self.assertFalse(stable['last_sample_ready'])
    def test_end_to_end_delay_and_mismatch(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);rng=np.random.default_rng(3); sharp=Image.fromarray(rng.integers(0,256,(40,40),dtype=np.uint8));sharp.save(root/'sharp.png');sharp.filter(ImageFilter.GaussianBlur(2)).save(root/'blur.png')
            identity=dict(scenario_id='synthetic',settings_sha256='a'*64,hardware_id='test')
            def run(n):return dict(**identity,samples=[{'ms':100*i,'png':'blur.png' if i<n else 'sharp.png'} for i in range(8)])
            doc=dict(**identity,roi=[0,0,40,40],reference='sharp.png',runs={'reference':run(1),'control':run(1),'candidate':run(4)})
            result=analyze(root,doc);self.assertEqual(result['candidate_delta_vs_reference_ms'],300)
            doc['runs']['candidate']['settings_sha256']='b'*64
            with self.assertRaises(ValueError):analyze(root,doc)

    def test_unstable_baseline_is_not_silently_ignored(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);rng=np.random.default_rng(7);sharp=Image.fromarray(rng.integers(0,256,(40,40),dtype=np.uint8));sharp.save(root/'sharp.png');sharp.filter(ImageFilter.GaussianBlur(2)).save(root/'blur.png')
            identity=dict(scenario_id='synthetic',settings_sha256='a'*64,hardware_id='test')
            def run(blur):return dict(**identity,samples=[{'ms':100*i,'png':'blur.png' if i in blur else 'sharp.png'} for i in range(10)])
            doc=dict(**identity,roi=[0,0,40,40],reference='sharp.png',runs={'reference':run(range(3,7)),'control':run(range(3,7)),'candidate':run([])})
            result=analyze(root,doc);self.assertEqual(result['status'],'reference_or_control_unstable_review_all_runs')
            self.assertEqual(result['runs']['reference']['stability']['estimated_blurred_ms'],400)
            doc['runs']['candidate']=run(range(3,7))
            self.assertEqual(analyze(root,doc)['status'],'reference_or_control_unstable_review_all_runs')
            doc['runs']['reference']=run([]);doc['runs']['control']=run([])
            self.assertEqual(analyze(root,doc)['status'],'candidate_ready_but_lost_nitidity_or_coverage')
            doc['runs']['candidate']['experiment']={'pool_residency':'1'}
            self.assertEqual(analyze(root,doc)['runs']['candidate']['experiment'],{'pool_residency':'1'})

if __name__=='__main__':unittest.main()

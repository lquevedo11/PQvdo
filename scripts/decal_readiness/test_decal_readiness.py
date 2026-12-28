import unittest,tempfile
from pathlib import Path
from PIL import Image,ImageFilter
import numpy as np
from decal_readiness import analyze,score,event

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
    def test_end_to_end_delay_and_mismatch(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d);rng=np.random.default_rng(3); sharp=Image.fromarray(rng.integers(0,256,(40,40),dtype=np.uint8));sharp.save(root/'sharp.png');sharp.filter(ImageFilter.GaussianBlur(2)).save(root/'blur.png')
            identity=dict(scenario_id='synthetic',settings_sha256='a'*64,hardware_id='test')
            def run(n):return dict(**identity,samples=[{'ms':100*i,'png':'blur.png' if i<n else 'sharp.png'} for i in range(8)])
            doc=dict(**identity,roi=[0,0,40,40],reference='sharp.png',runs={'reference':run(1),'control':run(1),'candidate':run(4)})
            result=analyze(root,doc);self.assertEqual(result['candidate_delta_vs_reference_ms'],300)
            doc['runs']['candidate']['settings_sha256']='b'*64
            with self.assertRaises(ValueError):analyze(root,doc)

if __name__=='__main__':unittest.main()

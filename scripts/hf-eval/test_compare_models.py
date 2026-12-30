import unittest
import numpy as np
from compare_models import frame_audio, ola, metric

class EvalTests(unittest.TestCase):
    def test_ola_identity_even_and_odd(self):
        rng=np.random.default_rng(31)
        for n in (4096,4453,12288):
            x=rng.normal(size=(2,n)).astype(np.float32)*0.03
            np.testing.assert_allclose(ola(frame_audio(x),n),x,rtol=1e-6,atol=1e-7)
    def test_metric_identity(self):
        x=np.random.default_rng(9).normal(size=(2,4096)).astype(np.float32)*0.02
        m=metric(x,x)
        self.assertEqual(m["hf_lsd_db"],0)
        self.assertEqual(m["low_lsd_db"],0)
        self.assertGreater(m["si_sdr_db"],60)
if __name__=="__main__":unittest.main()

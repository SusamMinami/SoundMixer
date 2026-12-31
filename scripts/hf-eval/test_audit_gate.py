import unittest
from audit_gate import replay

class GateTests(unittest.TestCase):
    def test_hysteresis_matches_source(self):
        self.assertEqual(replay([3,3,1,1,1,1]),[False,True,True,True,True,False])
    def test_indeterminate_does_not_reset(self):
        self.assertEqual(replay([3,None,3]),[False,False,True])
    def test_healthy_blocks_streak(self):
        self.assertEqual(replay([3,1,3]),[False,False,False])
if __name__=="__main__":unittest.main()

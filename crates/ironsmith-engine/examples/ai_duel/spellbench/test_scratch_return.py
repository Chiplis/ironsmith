import unittest
from scratch_plan import Unit
from scratch_return import reply, resolve


def unit(i,p,t,*keywords):
    return Unit(i,p,t,tuple(int(k in keywords) for k in range(11)),False,False,False,False,0)


class ReturnTest(unittest.TestCase):
    def test_any_surviving_block(self):
        a=unit(1,4,2)
        b=unit(2,1,1)
        self.assertTrue(reply((a,),(),5,4))
        self.assertFalse(reply((a,),(b,),5,4))
        self.assertTrue(reply((a._replace(flags=unit(1,4,2,0).flags),),(b,),5,4))

    def test_trample_and_lifelink(self):
        a=unit(1,5,5,6)
        b=unit(2,1,1,5)
        self.assertFalse(reply((a,),(b,),5,4))
        self.assertTrue(reply((a,),(b,),5,3))

    def test_one_blocker(self):
        a,b,c=unit(1,2,2),unit(2,2,2),unit(3,3,3)
        self.assertEqual(len(list(resolve((a,b),(c,),10,10))),3)
        self.assertTrue(reply((a,b),(c,),10,2))

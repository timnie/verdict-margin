// Shared synthetic Word pair for recording and keyboard checks.
const orig=['社区随访与复诊行为','研究团队对参加社区随访的居民开展了两次电话调查，记录复诊意愿及其影响因素。','结果显示，受访者的复诊率为63.7%，尚不足以推断因果关系。','在随访期间，两组居民均可使用相同的预约服务。','干预组的等待时间低于对照组。','调查仅纳入居住时间超过一年的居民。','研究采用匿名问卷，所有数据均在本地完成校验。'];
const rev=orig.slice();
rev[2]=orig[2].replace('63.7','78.9').replace('尚不足以推断','足以证明');
rev[4]=orig[4].replace('低于','高于');
rev[5]=orig[5].replace('仅','');
export {orig,rev};

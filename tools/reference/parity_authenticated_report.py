"""Publish compact comparisons, validated against the recorded original PNGs."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / 'docs/reference'
FIELDS = ('title','headings','buttons','inputs','menu','tables','frames','viewport','contentWidth')
SAMPLES = [('desktop', 'user'),('narrow','user-add-modal')]


def compact(source):
    collection=json.loads((source/'observations.json').read_text())
    assert collection['profile']=='default'
    folder=OUT/'authenticated'
    folder.mkdir(exist_ok=True)
    observations=[]
    for c in collection['cases']:
        a,b=c['flask'],c['rust']
        diff=c['pixel_difference']
        field_differences=[k for k in FIELDS if a['dom'][k]!=b['dom'][k]]
        urls=lambda record: sorted(set((row['method'],row['path'],row['status']) for row in record['responses']))
        for flavor in ('flask','rust'):
            shot=source/c[flavor]['screenshot']
            assert shot.parent==source and hashlib.sha256(shot.read_bytes()).hexdigest()==c[flavor]['sha256']
            if (c['size'],c['name']) in SAMPLES:
                shutil.copyfile(shot,folder/shot.name)
        observations.append({
            'viewport':c['size'],'case':c['name'],'role':c['role'],'original_status':a['status'],'rust_status':b['status'],
            'original_url':a['path'],'rust_url':b['path'],'different_dom_fields':field_differences,
            'http_only_in_original':sorted(set(urls(a))-set(urls(b))),
            'http_only_in_rust':sorted(set(urls(b))-set(urls(a))),
            'original_errors':a['errors'],'rust_errors':b['errors'],'pixel_difference':diff,
            'original_image':a['screenshot'],'rust_image':b['screenshot'],'original_sha256':a['sha256'],'rust_sha256':b['sha256'],
            'original_actions':a['action'],'rust_actions':b['action']
        })
    assert len(observations)>=46 and {'guest','admin','test','wind'}=={c['role'] for c in observations}
    for n in ('shell-user-tab','role-create-refresh-delete','monitor-two-polls'):
        assert {r['viewport'] for r in observations if r['case']==n}=={'desktop','narrow'}
    result={'source_commit':'97eda740fee635740f145757a6ced9488f9e6174','browser':collection['browser'],
            'captured_at':collection['capturedAt'],'raw':str((source/'observations.json').relative_to(ROOT)),
            'cases':observations}
    (OUT/'authenticated-results.json').write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
    return result


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--operations',action='store_true')
    parser.add_argument('source',type=Path)
    args=parser.parse_args()
    source=args.source.resolve()
    if args.operations:
        payload=json.loads((source/'operations.json').read_text())
        assert {r['size'] for r in payload['comparisons']}=={'desktop','narrow'}
        payload['raw']=str((source/'operations.json').relative_to(ROOT))
        for case in payload['comparisons']:
            for service in ('flask','rust'):
                record=case[service]
                assert record['photo']['afterDelete']=={'rows':0,'readStatus':404}
                if service == 'rust':
                    assert all(row['csrfHeader']=='x-csrf-token' for operation in ('photo','dictionary') for row in record[operation]['writes'])
                assert record['dictionary']['afterCategoryDelete']=={'types':0,'values':1}
                assert record['dictionary']['afterValueDelete']=={'types':1,'values':0}
                for name,shot in record['screenshots'].items():
                    img=source/shot['file']
                    assert img.parent==source and hashlib.sha256(img.read_bytes()).hexdigest()==shot['sha256']
                    if (name,case['size']) in [('photo-preview','desktop'),('dictionary-after-refresh','narrow')]:
                        shutil.copyfile(img,OUT/'authenticated'/img.name)
        (OUT/'authenticated-operations.json').write_text(json.dumps(payload,ensure_ascii=False,indent=2)+'\n')
        return
    result=compact(source)
    cases=result['cases']
    print('pairs',len(cases),'identical',sum(x['pixel_difference']['changed']==0 for x in cases),
          'DOM differences',[(x['case'],x['viewport'],x['different_dom_fields']) for x in cases if x['different_dom_fields']])
    print('http status differences',sum(x['original_status']!=x['rust_status'] for x in cases))


if __name__=='__main__':
    main()

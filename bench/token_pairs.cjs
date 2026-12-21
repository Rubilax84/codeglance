// Offline navigation tasks. Verify identical coverage before counting either
// result. No model, shell interpolation, transcript or agent account required.
const {execFileSync} = require('node:child_process')
const {getEncoding} = require('js-tiktoken')
const {readFileSync} = require('node:fs')
const assert = require('node:assert/strict')
const {resolve} = require('node:path')

const root = resolve(__dirname, '..')
const binary = process.argv[2] || 'codeglance'
const tokenizer = getEncoding('o200k_base')
const count = text => tokenizer.encode(text, [], []).length
const run = (bin, args) => execFileSync(bin, args, {cwd:root, encoding:'utf8', timeout:30000})
const names = ['blob_sha1', 'project_map', 'query_terms', 'file_outline_compact',
    'test_source', 'declaration_kinds', 'exported_names', 'promising_first',
    'shown_symbols', 'verified']

function pair(name) {
    const cg = run(binary, ['read', name, '--in', 'src'])
    const header = cg.split('\n')[0].match(/^(src\/[\w./-]+\.rs):(\d+)-(\d+)\s+function\s+(\w+)$/)
    assert(header && header[4] === name, name)
    const [,path,start,end] = header
    const lines = readFileSync(resolve(root,path),'utf8').split('\n')
    assert.equal(lines[end-1], '}', 'expected an entire top-level Rust function')
    const length = end-start
    const grep = (after, heading='--no-heading') => run('rg', ['--no-config','--color','never',heading,'-n',
        '-A',String(after),'-t','rust', '^([^ ]+ )?fn '+name+'\\b', 'src'])
    const window = grep(30)
    const exact = grep(length)
    const compact = grep(length, '--heading')
    assert.equal(compact.split('\n')[0],path)
    for (let i=+start; i<=+end; i++) {
        assert.equal(cg.split('\n')[i-start+1],i+'\t'+lines[i-1], name)
        const sep = i===+start ? ':' : '-'
        const row = path+sep+i+sep+lines[i-1]
        assert.equal(compact.split('\n')[i-start+1], i+sep+lines[i-1], name)
        for (const result of [window,exact]) assert(result.split('\n').includes(row), name)
    }
    return {name, codeglance:count(cg), rg30:count(window), rgExact:count(exact), rgCompact:count(compact)}
}

const tasks = names.map(pair)
const totals = Object.fromEntries(['codeglance','rg30','rgExact','rgCompact'].map(
    key => [key,tasks.reduce((n,t)=>n+t[key],0)]))
console.log(JSON.stringify({encoding:'o200k_base',tasks,totals},null,2))

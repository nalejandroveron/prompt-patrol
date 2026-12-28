import { describe, expect, test } from 'bun:test';
import {
  Actions,
  Always,
  Context,
  IfAgent,
  IfExec,
  IfGitBranch,
  IfGitDiff,
  IfInvocation,
  IfPrompt,
  IfTool,
  Rule,
  Tools,
  and,
  not,
  or,
  rules,
  sh,
} from './index.ts';

describe('prompt-patrol DSL', () => {
  test('sh tagged template builds argv-safe arrays', () => {
    const cmd = sh`pnpm biome format --write ${Context.FilePath}`;
    expect(cmd.argv).toEqual([
      'pnpm',
      'biome',
      'format',
      '--write',
      '${{pp:file_path}}',
    ]);

    const quoted = sh`echo "hello world" --file=${Context.FilePath}`;
    expect(quoted.argv).toEqual([
      'echo',
      'hello world',
      '--file=${{pp:file_path}}',
    ]);
  });

  test('serializes full policy to canonical IR', () => {
    const policy = rules({
      onError: 'fail-closed',
      stop: {
        maxRetries: 2,
        onMaxRetries: Actions.Notify('Stopped'),
      },
      SessionStart: [
        Rule({
          id: 'welcome',
          criterion: Always(),
          action: Actions.Inject('Workspace rules active.'),
        }),
      ],
      PreInvocation: [
        Rule({
          id: 'block-prod-drop',
          criterion: and(
            IfInvocation({ firstOnly: true }),
            IfPrompt(/drop\s+production/i),
          ),
          action: Actions.Deny('Refusing production drop prompt.'),
        }),
      ],
      BeforeTool: [
        Rule({
          id: 'no-main-edits',
          criterion: and(
            IfGitBranch(/^(main|master)$/),
            or(
              IfTool({ tool: [Tools.FileWrite, Tools.FileEdit] }),
              not(IfAgent('codex')),
            ),
          ),
          action: Actions.Deny('No edits on main'),
        }),
      ],
      AfterTool: [
        Rule({
          id: 'auto-format',
          criterion: IfTool({
            tool: [Tools.FileWrite, Tools.FileEdit],
            path: '**/*.{ts,tsx}',
          }),
          action: Actions.Shell(sh`pnpm biome format --write ${Context.FilePath}`),
        }),
      ],
      BeforeStop: [
        Rule({
          id: 'require-checks',
          criterion: and(
            IfGitDiff({ files: 'src/**' }),
            IfExec(['pnpm', 'typecheck'], { expectExitCode: 'non-zero' }),
          ),
          action: Actions.Deny(`Failed:\n${Context.LastExecOutput}`),
        }),
      ],
    });

    expect(policy.version).toBe(1);
    expect(policy.onError).toBe('fail-closed');
    expect(policy.SessionStart).toHaveLength(1);
    expect(policy.PreInvocation).toHaveLength(1);
    expect(policy.BeforeTool).toHaveLength(1);
    expect(policy.AfterTool).toHaveLength(1);
    expect(policy.BeforeStop).toHaveLength(1);
    expect(policy.BeforeStop[0].action).toEqual({
      type: 'deny',
      reason: 'Failed:\n${{pp:last_exec_output}}',
    });
  });
});

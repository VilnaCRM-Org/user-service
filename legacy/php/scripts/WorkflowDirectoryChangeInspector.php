<?php

declare(strict_types=1);

namespace App\Tools;

/**
 * Detects a step that can move away from the workspace root or redefine what the root means
 * (#478), so that `bash trusted/ci.sh` or `bash "$PWD/trusted/ci.sh"` may run another file.
 */
final class WorkflowDirectoryChangeInspector
{
    /**
     * The variables that name the workspace root or the places `cd` goes to. Redefining any
     * of them in a run block changes what `$PWD/trusted` or `trusted` resolves to.
     */
    private const ROOT_VARIABLES = 'PWD|OLDPWD|GITHUB_WORKSPACE|HOME|CDPATH';
    /**
     * The same root variables, which a step's own `env` map may not define either.
     */
    private const ENV_VARIABLES = ['PWD', 'OLDPWD', 'GITHUB_WORKSPACE', 'HOME', 'CDPATH'];
    /**
     * A directory-changing command word. The match is conservative: a `cd` that only appears as
     * an argument is a false positive, which removes the exemption and never grants one.
     */
    private const COMMAND = '/(?<![\w.-])(?:cd|pushd|popd)(?![\w.-])/';
    /**
     * Quotes and backslashes the shell removes before it runs a word (`c''d`, `"cd"`, `c\d`
     * are all `cd`), so a word is matched as the shell reads it.
     */
    private const QUOTING = '/[\'"\\\\]/';
    /**
     * ANSI-C (`$'\x63\x64'`) and locale (`$"cd"`) quoting can spell any command, so a script
     * that uses either is treated as changing the directory (fail closed).
     */
    private const ESCAPED_QUOTING = '/\$[\'"]/';
    private const AUTOCD = '/(?<![\w.-])shopt\b[^\n;&|]*\bautocd\b/';

    public function __construct(
        private readonly WorkflowRegex $regex,
    ) {
    }

    /**
     * Quotes and backslashes are removed first, as the shell does. True when the script
     * (comments already removed) changes the directory with `cd`, `pushd`, `popd` or
     * `shopt -s autocd`, uses ANSI-C or locale quoting, or names a root variable as a
     * target (`PWD=`, `read PWD`, `printf -v HOME`, `for PWD in`), or when the step's `env`
     * map defines one.
     */
    public function changes(string $script, array|string|int|float|bool|null $env): bool
    {
        if ($this->regex->matches(self::ESCAPED_QUOTING, $script)) {
            return true;
        }
        $script = $this->regex->replace(self::QUOTING, '', $script);

        return $this->regex->matches(self::COMMAND, $script)
            || $this->regex->matches(self::AUTOCD, $script)
            || $this->assignsRootVariable($script)
            || $this->envDefinesRoot($env);
    }

    /**
     * A root variable named as a bare word, not read as `$NAME` or `${NAME}`, can be a target:
     * `NAME=`, `read NAME`, `printf -v NAME`, `for NAME in`, `export NAME`, `unset NAME`.
     */
    private function assignsRootVariable(string $script): bool
    {
        $pattern = sprintf('/(?<![\w$.{-])(?:%s)(?![\w-])/', self::ROOT_VARIABLES);

        return $this->regex->matches($pattern, $script);
    }

    private function envDefinesRoot(array|string|int|float|bool|null $env): bool
    {
        return is_array($env) && array_intersect(self::ENV_VARIABLES, array_keys($env)) !== [];
    }
}

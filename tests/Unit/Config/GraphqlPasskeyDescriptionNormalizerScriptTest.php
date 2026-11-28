<?php

declare(strict_types=1);

namespace App\Tests\Unit\Config;

use App\Tests\Unit\UnitTestCase;

final class GraphqlPasskeyDescriptionNormalizerScriptTest extends UnitTestCase
{
    private const SIGN_IN_COMPLETE = 'Verifies WebAuthn assertion and returns authentication data.';

    private string $specPath;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->specPath = sys_get_temp_dir() . '/graphql-spec-' . bin2hex(random_bytes(6));
    }

    #[\Override]
    protected function tearDown(): void
    {
        if (is_file($this->specPath)) {
            unlink($this->specPath);
        }

        parent::tearDown();
    }

    public function testAlreadyNormalizedSpecPassesUnchanged(): void
    {
        $spec = $this->specWithSignInCompleteDescription(self::SIGN_IN_COMPLETE);
        file_put_contents($this->specPath, $spec);

        [$exitCode] = $this->runScript();

        self::assertSame(0, $exitCode);
        self::assertSame($spec, file_get_contents($this->specPath));
    }

    public function testGeneratedDefaultIsReplaced(): void
    {
        file_put_contents(
            $this->specPath,
            $this->specWithSignInCompleteDescription('PasskeySignInCompletes a AuthPayload.')
        );

        [$exitCode, $output] = $this->runScript();

        self::assertSame(0, $exitCode);
        self::assertStringContainsString('1 generated defaults replaced', $output);
        self::assertSame(
            $this->specWithSignInCompleteDescription(self::SIGN_IN_COMPLETE),
            file_get_contents($this->specPath)
        );
    }

    public function testMissingDescriptionFails(): void
    {
        file_put_contents($this->specPath, $this->specWithSignInCompleteDescription('Other.'));

        [$exitCode, $output] = $this->runScript();

        self::assertSame(1, $exitCode);
        self::assertStringContainsString(
            'Normalized description not found on passkeySignInCompleteUser.',
            $output
        );
    }

    /**
     * @return array{0: int, 1: string}
     */
    private function runScript(): array
    {
        $script = dirname(__DIR__, 3) . '/scripts/normalize-graphql-passkey-descriptions.php';
        $output = [];
        exec(
            sprintf(
                '%s %s %s 2>&1',
                escapeshellarg(PHP_BINARY),
                escapeshellarg($script),
                escapeshellarg($this->specPath)
            ),
            $output,
            $exitCode
        );

        return [$exitCode, implode("\n", $output)];
    }

    private function specWithSignInCompleteDescription(string $signInComplete): string
    {
        $descriptions = [
            'passkeySignUpOptionsUser' => 'Creates WebAuthn public key creation options '
                . 'for a new passkey-backed account.',
            'passkeySignUpCompleteUser' => 'Verifies WebAuthn attestation, creates the account, stores the passkey, '
                . 'and returns authentication data.',
            'passkeySignInOptionsUser' => 'Creates WebAuthn public key request options for passkey sign-in.',
            'passkeySignInCompleteUser' => $signInComplete,
            'passkeyRegistrationOptionsUser' => 'Creates WebAuthn public key creation options '
                . 'for the authenticated user.',
            'passkeyRegistrationCompleteUser' => 'Verifies WebAuthn attestation and stores a passkey '
                . 'for the authenticated user.',
        ];
        $spec = "type Mutation {\n";
        foreach ($descriptions as $field => $description) {
            $spec .= sprintf("  \"%s\"\n  %s(input: %sInput!): %sPayload\n\n", $description, $field, $field, $field);
        }

        return $spec . "}\n";
    }
}

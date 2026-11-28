<?php

declare(strict_types=1);

namespace App\Tests\Unit\Config;

use App\Tests\Unit\UnitTestCase;
use Symfony\Component\Yaml\Yaml;

final class GraphqlPasskeyDescriptionNormalizerScriptTest extends UnitTestCase
{
    private const AUTH_PAYLOAD_RESOURCE = 'App\User\Application\DTO\AuthPayload';
    private const SIGN_IN_COMPLETE = 'passkeySignInComplete';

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

    public function testScriptEnforcesTheDescriptionsConfiguredInAuthPayloadYaml(): void
    {
        $descriptions = $this->configuredPasskeyDescriptions();
        file_put_contents($this->specPath, $this->buildSpec($descriptions));

        [$exitCode, $output] = $this->runScript();

        self::assertCount(6, $descriptions);
        self::assertSame(0, $exitCode, $output);
    }

    public function testAlreadyNormalizedSpecPassesUnchanged(): void
    {
        $spec = $this->buildSpec($this->configuredPasskeyDescriptions());
        file_put_contents($this->specPath, $spec);

        [$exitCode] = $this->runScript();

        self::assertSame(0, $exitCode);
        self::assertSame($spec, file_get_contents($this->specPath));
    }

    public function testGeneratedDefaultIsReplaced(): void
    {
        $descriptions = $this->configuredPasskeyDescriptions();
        $normalizedSpec = $this->buildSpec($descriptions);
        $descriptions[self::SIGN_IN_COMPLETE] = 'PasskeySignInCompletes a AuthPayload.';
        file_put_contents($this->specPath, $this->buildSpec($descriptions));

        [$exitCode, $output] = $this->runScript();

        self::assertSame(0, $exitCode);
        self::assertStringContainsString('1 generated defaults replaced', $output);
        self::assertSame($normalizedSpec, file_get_contents($this->specPath));
    }

    public function testMissingDescriptionFails(): void
    {
        $descriptions = $this->configuredPasskeyDescriptions();
        $descriptions[self::SIGN_IN_COMPLETE] = 'Other.';
        file_put_contents($this->specPath, $this->buildSpec($descriptions));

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

    /**
     * @return array<string, string>
     */
    private function configuredPasskeyDescriptions(): array
    {
        $config = Yaml::parseFile(
            dirname(__DIR__, 3) . '/config/api_platform/resources/AuthPayload.yaml'
        );
        $operations = $config['resources'][self::AUTH_PAYLOAD_RESOURCE]['graphQlOperations'];
        $descriptions = [];

        foreach ($operations as $operation) {
            if (str_starts_with($operation['name'] ?? '', 'passkey')) {
                $descriptions[$operation['name']] = $operation['description'];
            }
        }

        return $descriptions;
    }

    /**
     * @param array<string, string> $descriptions
     */
    private function buildSpec(array $descriptions): string
    {
        $spec = "type Mutation {\n";
        foreach ($descriptions as $operation => $description) {
            $field = $operation . 'User';
            $spec .= sprintf(
                "  \"%s\"\n  %s(input: %sInput!): %sPayload\n\n",
                $description,
                $field,
                $field,
                $field
            );
        }

        return $spec . "}\n";
    }
}

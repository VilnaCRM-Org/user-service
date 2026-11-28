<?php

declare(strict_types=1);

namespace App\Tests\Unit\Config;

use App\Shared\Application\Factory\FrontendUrlFactory;
use App\Tests\Unit\UnitTestCase;
use Symfony\Component\Dotenv\Dotenv;
use Symfony\Component\Yaml\Yaml;

/**
 * Guards that frontend links come from FRONTEND_BASE_URL and never from API_BASE_URL.
 */
final class FrontendBaseUrlWiringTest extends UnitTestCase
{
    public function testCommittedEnvShipsEmptyFailClosedDefault(): void
    {
        self::assertSame('', $this->frontendBaseUrlFrom('/.env'));
    }

    /**
     * @dataProvider envFileProvider
     */
    public function testEnvFileDefinesAValidFrontendOrigin(string $envFile): void
    {
        self::assertSame(
            'http://localhost:3000',
            (new FrontendUrlFactory($this->frontendBaseUrlFrom($envFile)))->create('')
        );
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function envFileProvider(): iterable
    {
        yield '.env.dev' => ['/.env.dev'];
        yield '.env.test' => ['/.env.test'];
        yield '.env.load_test' => ['/.env.load_test'];
        yield '.env.schemathesis' => ['/.env.schemathesis'];
    }

    public function testFactoryIsBoundToFrontendBaseUrlOnly(): void
    {
        $config = Yaml::parseFile(
            $this->projectDir() . '/config/services.yaml',
            Yaml::PARSE_CUSTOM_TAGS
        );

        self::assertSame(
            ['$frontendBaseUrl' => '%env(FRONTEND_BASE_URL)%'],
            $config['services'][FrontendUrlFactory::class]['arguments'] ?? null
        );
    }

    private function frontendBaseUrlFrom(string $envFile): string
    {
        $path = $this->projectDir() . $envFile;
        self::assertFileExists($path);

        $parsed = (new Dotenv())->parse((string) file_get_contents($path), $path);
        self::assertArrayHasKey('FRONTEND_BASE_URL', $parsed);

        return $parsed['FRONTEND_BASE_URL'];
    }

    private function projectDir(): string
    {
        return dirname(__DIR__, 3);
    }
}

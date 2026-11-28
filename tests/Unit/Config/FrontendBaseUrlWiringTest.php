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
    /**
     * @dataProvider envFileProvider
     */
    public function testEnvFileDefinesAValidFrontendOrigin(string $envFile): void
    {
        $path = $this->projectDir() . $envFile;
        self::assertFileExists($path);

        $parsed = (new Dotenv())->parse((string) file_get_contents($path), $path);

        self::assertArrayHasKey('FRONTEND_BASE_URL', $parsed);
        self::assertSame(
            'http://localhost:3000',
            (new FrontendUrlFactory($parsed['FRONTEND_BASE_URL']))->create('')
        );
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function envFileProvider(): iterable
    {
        yield '.env' => ['/.env'];
        yield '.env.test' => ['/.env.test'];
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

    private function projectDir(): string
    {
        return dirname(__DIR__, 3);
    }
}

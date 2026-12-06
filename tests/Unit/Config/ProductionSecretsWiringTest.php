<?php

declare(strict_types=1);

namespace App\Tests\Unit\Config;

use App\Shared\Application\EventListener\ProductionSecretsConfigurationListener;
use App\Tests\Unit\UnitTestCase;
use RuntimeException;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\Event\ConsoleCommandEvent;
use Symfony\Component\Console\Input\ArrayInput;
use Symfony\Component\Console\Output\BufferedOutput;
use Symfony\Component\Dotenv\Dotenv;
use Symfony\Component\Yaml\Yaml;

/**
 * Guards that the production boot check really trips on what `.env` commits and that the
 * container hands it the variables the application actually uses.
 */
final class ProductionSecretsWiringTest extends UnitTestCase
{
    public function testCommittedEnvDefaultsAreRefusedInProduction(): void
    {
        $env = $this->committedEnv();

        $this->expectException(RuntimeException::class);

        (new ProductionSecretsConfigurationListener(
            'prod',
            $env['APP_SECRET'],
            $env['MONGODB_URL']
        ))->onConsoleCommand(
            new ConsoleCommandEvent(new Command('test'), new ArrayInput([]), new BufferedOutput())
        );
    }

    public function testCommittedAppSecretIsTheGuardedDefault(): void
    {
        self::assertSame(
            ProductionSecretsConfigurationListener::COMMITTED_APP_SECRET,
            $this->committedEnv()['APP_SECRET']
        );
    }

    public function testCommittedDatabasePasswordIsTheGuardedDefault(): void
    {
        $env = $this->committedEnv();

        self::assertSame(
            ProductionSecretsConfigurationListener::COMMITTED_DATABASE_PASSWORD,
            $env['MONGODB_PASSWORD']
        );
        self::assertSame(
            'mongodb://root:' . $env['MONGODB_PASSWORD'] . '@database:27017',
            $env['MONGODB_URL']
        );
    }

    public function testListenerIsWiredToTheVariablesTheApplicationUses(): void
    {
        $config = Yaml::parseFile(
            $this->projectDir() . '/config/services.yaml',
            Yaml::PARSE_CUSTOM_TAGS
        );
        $service = $config['services'][ProductionSecretsConfigurationListener::class] ?? [];

        self::assertSame(
            [
                '$appEnv' => '%kernel.environment%',
                '$appSecret' => '%env(default::APP_SECRET)%',
                '$mongodbUrl' => '%env(default::MONGODB_URL)%',
            ],
            $service['arguments'] ?? null
        );
        self::assertSame(
            ['kernel.request', 'console.command'],
            array_column($service['tags'] ?? [], 'event')
        );
    }

    public function testFrameworkAndOdmConnectionReadTheGuardedVariables(): void
    {
        $packages = $this->projectDir() . '/config/packages';
        $framework = (string) file_get_contents($packages . '/framework.yaml');
        $odm = (string) file_get_contents($packages . '/doctrine_mongodb.yaml');

        self::assertStringContainsString("secret: '%env(APP_SECRET)%'", $framework);
        self::assertStringContainsString("server: '%env(MONGODB_URL)%'", $odm);
    }

    /**
     * @return array<string, string>
     */
    private function committedEnv(): array
    {
        $path = $this->projectDir() . '/.env';

        return (new Dotenv())->parse((string) file_get_contents($path), $path);
    }

    private function projectDir(): string
    {
        return dirname(__DIR__, 3);
    }
}

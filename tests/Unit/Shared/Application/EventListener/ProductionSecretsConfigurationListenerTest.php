<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\EventListener;

use App\Shared\Application\EventListener\ProductionSecretsConfigurationListener;
use App\Tests\Unit\UnitTestCase;
use PHPUnit\Framework\Attributes\DataProvider;
use RuntimeException;
use Symfony\Component\Console\Command\Command;
use Symfony\Component\Console\Event\ConsoleCommandEvent;
use Symfony\Component\Console\Input\ArrayInput;
use Symfony\Component\Console\Output\BufferedOutput;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpKernel\Event\RequestEvent;
use Symfony\Component\HttpKernel\HttpKernelInterface;

final class ProductionSecretsConfigurationListenerTest extends UnitTestCase
{
    private const REAL_SECRET = 'b7c1f0d2a94e4c6f8a3d5e7b9c1d2e3f';
    private const REAL_URL = 'mongodb://app:Zk9vQ2mX7pLw@db.internal:27017/user';
    private const APP_SECRET_MESSAGE = 'Set APP_SECRET in production via deployment secrets';
    private const DATABASE_MESSAGE = 'Set MONGODB_URL in production via deployment secrets';

    public function testAllowsCommittedDefaultsOutsideProduction(): void
    {
        foreach (['dev', 'test', 'load_test', 'schemathesis'] as $environment) {
            $this->listener($environment, $this->committedSecret(), $this->committedUrl())
                ->onKernelRequest($this->mainRequest());
        }

        $this->addToAssertionCount(1);
    }

    #[DataProvider('unsafeAppSecretProvider')]
    public function testRefusesUnsafeAppSecretInProduction(?string $secret): void
    {
        $this->expectException(RuntimeException::class);
        $this->expectExceptionMessage(self::APP_SECRET_MESSAGE);

        $this->listener('prod', $secret, self::REAL_URL)->onKernelRequest($this->mainRequest());
    }

    /**
     * @return iterable<string, array{string|null}>
     */
    public static function unsafeAppSecretProvider(): iterable
    {
        $default = ProductionSecretsConfigurationListener::COMMITTED_APP_SECRET;

        yield 'committed default' => [$default];
        yield 'padded default' => ['  ' . $default . "\n"];
        yield 'empty' => [''];
        yield 'blank' => ["  \t"];
        yield 'missing' => [null];
    }

    #[DataProvider('unsafeMongodbUrlProvider')]
    public function testRefusesUnsafeDatabasePasswordInProduction(?string $url): void
    {
        $this->expectException(RuntimeException::class);
        $this->expectExceptionMessage(self::DATABASE_MESSAGE);

        $this->listener('prod', self::REAL_SECRET, $url)->onKernelRequest($this->mainRequest());
    }

    /**
     * @return iterable<string, array{string|null}>
     */
    public static function unsafeMongodbUrlProvider(): iterable
    {
        yield 'committed url' => ['mongodb://root:secret@database:27017'];
        yield 'default password, other user' => ['mongodb://app:secret@db:27017/user?tls=true'];
        yield 'srv scheme' => ['mongodb+srv://app:secret@cluster.example.com/user'];
        yield 'percent-encoded default' => ['mongodb://app:%73ecret@db:27017'];
        yield 'empty password' => ['mongodb://app:@db:27017'];
        yield 'no password' => ['mongodb://app@db:27017'];
        yield 'no credentials' => ['mongodb://db:27017'];
        yield 'blank password' => ['mongodb://app:%20%20@db:27017'];
        yield 'url not at the start' => ['x-mongodb://app:Zk9vQ2mX7pLw@db:27017'];
        yield 'not a mongodb url' => ['postgres://app:Zk9vQ2mX7pLw@db'];
        yield 'empty' => [''];
        yield 'missing' => [null];
    }

    #[DataProvider('safeMongodbUrlProvider')]
    public function testAllowsRealSecretsInProduction(string $url): void
    {
        $this->listener('prod', self::REAL_SECRET, $url)->onKernelRequest($this->mainRequest());

        $this->addToAssertionCount(1);
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function safeMongodbUrlProvider(): iterable
    {
        yield 'plain' => [self::REAL_URL];
        yield 'srv scheme' => ['mongodb+srv://app:Zk9vQ2mX7pLw@cluster.example.com/user'];
        yield 'replica set' => ['mongodb://app:Zk9vQ2mX7pLw@h1:27017,h2:27017/user?tls=true'];
        yield 'empty user name' => ['mongodb://:Zk9vQ2mX7pLw@db:27017'];
        yield 'encoded password' => ['mongodb://app:p%40ss%2Fword%3A1@db:27017'];
        yield 'password containing the default' => ['mongodb://app:my-secret-9@db:27017'];
    }

    public function testChecksTheAppSecretBeforeTheDatabasePassword(): void
    {
        $this->expectExceptionMessage(self::APP_SECRET_MESSAGE);

        $this->listener('prod', '', 'mongodb://root:secret@database:27017')
            ->onKernelRequest($this->mainRequest());
    }

    public function testIgnoresSubRequests(): void
    {
        $event = new RequestEvent(
            $this->createMock(HttpKernelInterface::class),
            Request::create('/'),
            HttpKernelInterface::SUB_REQUEST
        );

        $this->listener('prod', null, null)->onKernelRequest($event);

        $this->addToAssertionCount(1);
    }

    public function testRefusesConsoleCommandsWithDefaultsInProduction(): void
    {
        $this->expectException(RuntimeException::class);
        $this->expectExceptionMessage(self::APP_SECRET_MESSAGE);

        $this->listener('prod', $this->committedSecret(), self::REAL_URL)
            ->onConsoleCommand($this->consoleEvent(new Command('test')));
    }

    public function testRefusesConsoleCommandsWithDefaultDatabasePasswordInProduction(): void
    {
        $this->expectException(RuntimeException::class);
        $this->expectExceptionMessage(self::DATABASE_MESSAGE);

        $this->listener('prod', self::REAL_SECRET, $this->committedUrl())
            ->onConsoleCommand($this->consoleEvent(new Command('test')));
    }

    public function testAllowsConsoleCommandsWithRealSecretsInProduction(): void
    {
        $this->listener('prod', self::REAL_SECRET, self::REAL_URL)
            ->onConsoleCommand($this->consoleEvent(new Command('test')));

        $this->addToAssertionCount(1);
    }

    public function testIgnoresConsoleEventsWithoutCommand(): void
    {
        $this->listener('prod', null, null)->onConsoleCommand($this->consoleEvent(null));

        $this->addToAssertionCount(1);
    }

    private function listener(
        string $environment,
        ?string $secret,
        ?string $url
    ): ProductionSecretsConfigurationListener {
        return new ProductionSecretsConfigurationListener($environment, $secret, $url);
    }

    private function mainRequest(): RequestEvent
    {
        return new RequestEvent(
            $this->createMock(HttpKernelInterface::class),
            Request::create('/'),
            HttpKernelInterface::MAIN_REQUEST
        );
    }

    private function consoleEvent(?Command $command): ConsoleCommandEvent
    {
        return new ConsoleCommandEvent($command, new ArrayInput([]), new BufferedOutput());
    }

    private function committedSecret(): string
    {
        return ProductionSecretsConfigurationListener::COMMITTED_APP_SECRET;
    }

    private function committedUrl(): string
    {
        return 'mongodb://root:secret@database:27017';
    }
}

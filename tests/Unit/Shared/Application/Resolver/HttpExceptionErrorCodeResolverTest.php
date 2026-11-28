<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\Resolver;

use App\Shared\Application\Resolver\HttpExceptionErrorCodeResolver;
use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\User;
use Symfony\Component\HttpKernel\Exception\HttpException;

final class HttpExceptionErrorCodeResolverTest extends UnitTestCase
{
    private HttpExceptionErrorCodeResolver $resolver;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->resolver = new HttpExceptionErrorCodeResolver();
    }

    /**
     * @dataProvider knownMessageProvider
     */
    public function testKnownMessageGetsItsOwnCode(
        int $status,
        string $message,
        string $expectedCode
    ): void {
        $exception = new HttpException($status, $message);

        $this->assertSame($expectedCode, $this->resolver->resolve($exception));
    }

    /**
     * @return array<int, array{int, string, string}>
     */
    public static function knownMessageProvider(): array
    {
        return [
            [401, User::TWO_FACTOR_CODE_INVALID_MESSAGE, 'TWO_FACTOR_CODE_INVALID'],
            [
                401,
                User::TWO_FACTOR_SESSION_EXPIRED_MESSAGE,
                'TWO_FACTOR_SESSION_EXPIRED',
            ],
            [
                401,
                User::TWO_FACTOR_SETUP_NOT_INITIATED_MESSAGE,
                'TWO_FACTOR_SETUP_NOT_INITIATED',
            ],
            [403, User::TWO_FACTOR_NOT_ENABLED_MESSAGE, 'TWO_FACTOR_NOT_ENABLED'],
            [
                409,
                User::TWO_FACTOR_ALREADY_ENABLED_MESSAGE,
                'TWO_FACTOR_ALREADY_ENABLED',
            ],
            [
                403,
                User::TWO_FACTOR_REAUTH_REQUIRED_MESSAGE,
                'REAUTHENTICATION_REQUIRED',
            ],
        ];
    }

    /**
     * @dataProvider messageConstantProvider
     */
    public function testEveryMappedMessageIsUsedAtAThrowSite(string $constant): void
    {
        $reference = 'User::' . $constant;
        $found = false;
        $files = new \RecursiveIteratorIterator(
            new \RecursiveDirectoryIterator(__DIR__ . '/../../../../../src')
        );
        foreach ($files as $file) {
            $found = $found || $this->referencesThrowSite($file, $reference);
        }

        $this->assertTrue($found, $constant . ' is not thrown anywhere in src');
    }

    /**
     * @return iterable<string, array{string}>
     */
    public static function messageConstantProvider(): iterable
    {
        foreach (array_keys((new \ReflectionClass(User::class))->getConstants()) as $name) {
            if (str_starts_with($name, 'TWO_FACTOR_')) {
                yield $name => [$name];
            }
        }
    }

    /**
     * @dataProvider statusProvider
     */
    public function testUnknownMessageFallsBackToStatusCode(
        int $status,
        string $expectedCode
    ): void {
        $exception = new HttpException($status, 'Unlisted message.');

        $this->assertSame($expectedCode, $this->resolver->resolve($exception));
    }

    /**
     * @return iterable<string, array{int, string}>
     */
    public static function statusProvider(): iterable
    {
        yield '400' => [400, 'BAD_REQUEST'];
        yield '401' => [401, 'UNAUTHORIZED'];
        yield '403' => [403, 'FORBIDDEN'];
        yield '404' => [404, 'NOT_FOUND'];
        yield '409' => [409, 'CONFLICT'];
        yield '422' => [422, 'UNPROCESSABLE_ENTITY'];
        yield '429' => [429, 'TOO_MANY_REQUESTS'];
        yield 'other 4xx' => [413, 'CLIENT_ERROR'];
        yield '499' => [499, 'CLIENT_ERROR'];
        yield '500' => [500, 'SERVER_ERROR'];
        yield '503' => [503, 'SERVER_ERROR'];
    }

    private function referencesThrowSite(\SplFileInfo $file, string $reference): bool
    {
        $declaringFiles = ['User.php', 'HttpExceptionErrorCodeResolver.php'];
        if ($file->getExtension() !== 'php'
            || in_array($file->getBasename(), $declaringFiles, true)) {
            return false;
        }

        return str_contains((string) file_get_contents($file->getPathname()), $reference);
    }
}

<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Exception;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Exception\DomainException;
use App\User\Domain\Exception\PasswordResetException;
use App\User\Domain\Exception\PasswordResetTokenExpiredException;
use App\User\Domain\Exception\UserTimedOutException;
use DateTimeImmutable;
use ReflectionClass;

/**
 * Guards the published catalogue of GraphQL error codes
 * (docs/graphql-error-codes.md). A released code never changes.
 */
final class DomainExceptionCatalogueTest extends UnitTestCase
{
    private const RELEASED_CODES = [
        'InvalidPasswordException' => 'INVALID_PASSWORD',
        'DuplicateEmailException' => 'EMAIL_ALREADY_REGISTERED',
        'UserNotFoundException' => 'USER_NOT_FOUND',
        'TokenNotFoundException' => 'CONFIRMATION_TOKEN_NOT_FOUND',
        'UserTimedOutException' => 'CONFIRMATION_RESEND_TOO_SOON',
        'PasswordResetTokenNotFoundException' => 'PASSWORD_RESET_TOKEN_NOT_FOUND',
        'PasswordResetTokenExpiredException' => 'PASSWORD_RESET_TOKEN_EXPIRED',
        'PasswordResetTokenAlreadyUsedException' => 'PASSWORD_RESET_TOKEN_ALREADY_USED',
        'PasswordResetTokenMismatchException' => 'PASSWORD_RESET_TOKEN_MISMATCH',
        'PasswordResetRateLimitExceededException' => 'PASSWORD_RESET_RATE_LIMITED',
        'EmailChangeTokenNotFoundException' => 'EMAIL_CHANGE_TOKEN_NOT_FOUND',
        'EmailChangeTokenExpiredException' => 'EMAIL_CHANGE_TOKEN_EXPIRED',
        'PasswordAlreadySetException' => 'PASSWORD_ALREADY_SET',
        'InvalidAvatarException' => 'INVALID_AVATAR',
    ];

    public function testEveryDomainExceptionHasAStableCode(): void
    {
        $classes = $this->domainExceptionClasses();
        $this->assertNotEmpty($classes);

        $codes = [];
        foreach ($classes as $class) {
            $code = $this->codeOf($class);
            $this->assertMatchesRegularExpression(
                '/^[A-Z][A-Z0-9]*(_[A-Z0-9]+)*$/',
                $code,
                $class . ' needs an UPPER_SNAKE_CASE error code'
            );
            $codes[$class] = $code;
        }

        $this->assertSame(
            $codes,
            array_unique($codes),
            'Error codes must be unique across domain exceptions'
        );
    }

    public function testReleasedCodesNeverChange(): void
    {
        $actual = [];
        foreach ($this->domainExceptionClasses() as $class) {
            $actual[(new ReflectionClass($class))->getShortName()] =
                $this->codeOf($class);
        }

        $this->assertEquals(self::RELEASED_CODES, $actual);
    }

    public function testErrorCodeConstantMatchesGetter(): void
    {
        foreach ($this->domainExceptionClasses() as $class) {
            $this->assertSame($class::ERROR_CODE, $this->codeOf($class));
        }
    }

    public function testExceptionsWithoutDataExposeNoExtensions(): void
    {
        foreach ($this->domainExceptionClasses() as $class) {
            if ($class === UserTimedOutException::class) {
                continue;
            }

            $exception = (new ReflectionClass($class))
                ->newInstanceWithoutConstructor();
            $this->assertSame([], $exception->getErrorExtensions());
        }
    }

    public function testAbstractBasesAreNotPartOfTheCatalogue(): void
    {
        $classes = $this->domainExceptionClasses();

        $this->assertTrue(
            (new ReflectionClass(PasswordResetException::class))->isAbstract()
        );
        $this->assertNotContains(PasswordResetException::class, $classes);
        $this->assertContains(PasswordResetTokenExpiredException::class, $classes);
    }

    public function testResendTooSoonExposesRetryAtAsIso8601(): void
    {
        $retryAt = new DateTimeImmutable('2026-01-02T14:05:00+00:00');

        $extensions = (new UserTimedOutException($retryAt))
            ->getErrorExtensions();

        $this->assertSame(
            ['retryAt' => '2026-01-02T14:05:00+00:00'],
            $extensions
        );
    }

    /**
     * @return array<class-string<DomainException>>
     */
    private function domainExceptionClasses(): array
    {
        $classes = [];
        $files = glob(
            dirname(__DIR__, 5) . '/src/User/Domain/Exception/*Exception.php'
        );
        foreach ($files as $file) {
            $class = 'App\\User\\Domain\\Exception\\' . basename($file, '.php');
            if (
                is_subclass_of($class, DomainException::class)
                && !(new ReflectionClass($class))->isAbstract()
            ) {
                $classes[] = $class;
            }
        }

        return $classes;
    }

    /**
     * @param class-string<DomainException> $class
     */
    private function codeOf(string $class): string
    {
        return (new ReflectionClass($class))
            ->newInstanceWithoutConstructor()
            ->getErrorCode();
    }
}

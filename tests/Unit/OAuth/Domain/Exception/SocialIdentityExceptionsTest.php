<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Domain\Exception;

use App\OAuth\Domain\Exception\LastSignInMethodException;
use App\OAuth\Domain\Exception\LinkSessionEndedException;
use App\OAuth\Domain\Exception\ProviderAccountAlreadyLinkedException;
use App\OAuth\Domain\Exception\ProviderAlreadyLinkedException;
use App\OAuth\Domain\Exception\SocialIdentityException;
use App\OAuth\Domain\Exception\SocialIdentityNotFoundException;
use App\OAuth\Domain\Exception\SocialIdentityUnlinkedException;
use App\Tests\Unit\UnitTestCase;
use PHPUnit\Framework\Attributes\DataProvider;

final class SocialIdentityExceptionsTest extends UnitTestCase
{
    private const CONTRACTS = [
        'provider account linked elsewhere' => [
            ProviderAccountAlreadyLinkedException::class,
            'provider_account_already_linked',
            'error.provider-account-already-linked',
            'The provider account is already linked to a user',
        ],
        'provider already linked' => [
            ProviderAlreadyLinkedException::class,
            'provider_already_linked',
            'error.provider-already-linked',
            'The user already has this provider linked',
        ],
        'last sign-in method' => [
            LastSignInMethodException::class,
            'last_sign_in_method',
            'error.last-sign-in-method',
            'The last way to sign in cannot be removed',
        ],
        'identity not found' => [
            SocialIdentityNotFoundException::class,
            'social_identity_not_found',
            'error.social-identity-not-found',
            'The provider is not linked to the user',
        ],
        'identity unlinked' => [
            SocialIdentityUnlinkedException::class,
            'social_identity_unlinked',
            'error.social-identity-unlinked',
            'The provider account was unlinked from the matching user',
        ],
        'link session ended' => [
            LinkSessionEndedException::class,
            'link_session_ended',
            'error.link-session-ended',
            'The session that started the link flow has ended',
        ],
    ];

    /**
     * @return array<string, array{class-string<SocialIdentityException>, string, string, string}>
     */
    public static function exceptionProvider(): array
    {
        return self::CONTRACTS;
    }

    /**
     * @param class-string<SocialIdentityException> $class
     */
    #[DataProvider('exceptionProvider')]
    public function testExposesStableContract(
        string $class,
        string $errorCode,
        string $translationTemplate,
        string $message,
    ): void {
        $exception = new $class();

        $this->assertSame($errorCode, $exception->getErrorCode());
        $this->assertSame($translationTemplate, $exception->getTranslationTemplate());
        $this->assertSame($message, $exception->getMessage());
        $this->assertSame([], $exception->getTranslationArgs());
    }
}

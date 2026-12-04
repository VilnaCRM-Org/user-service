<?php

declare(strict_types=1);

namespace App\OAuth\Application\EventListener;

use App\OAuth\Domain\Exception\InvalidStateException;
use App\OAuth\Domain\Exception\MissingOAuthParametersException;
use App\OAuth\Domain\Exception\OAuthEmailUnavailableException;
use App\OAuth\Domain\Exception\OAuthProviderException;
use App\OAuth\Domain\Exception\ProviderAccountAlreadyLinkedException;
use App\OAuth\Domain\Exception\ProviderAlreadyLinkedException;
use App\OAuth\Domain\Exception\ProviderMismatchException;
use App\OAuth\Domain\Exception\SocialIdentityUnlinkedException;
use App\OAuth\Domain\Exception\StateExpiredException;
use App\OAuth\Domain\Exception\UnconfirmedAccountLinkException;
use App\OAuth\Domain\Exception\UnsupportedProviderException;
use App\OAuth\Domain\Exception\UnverifiedProviderEmailException;
use App\User\Domain\Exception\DuplicateEmailException;
use Psr\Log\LoggerInterface;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Event\ExceptionEvent;
use Throwable;

/**
 * @psalm-api
 */
final class OAuthExceptionListener
{
    private const OAUTH_SOCIAL_CALLBACK_PATTERN = '#^/api/auth/social/[^/]+/callback$#';

    /**
     * Maps each handled OAuth exception to a stable client contract.
     *
     * The `detail` values are static, provider-agnostic, and safe to expose to
     * unauthenticated clients. Raw exception messages are never returned because
     * they may embed upstream provider error bodies, request URLs (with
     * client_id query parameters), internal hostnames, or HTTP status lines
     * (CWE-209). The full exception message and trace are logged server-side.
     */
    private const ERROR_CODE_MAP = [
        UnsupportedProviderException::class => [
            'error_code' => 'unsupported_provider',
            'status' => Response::HTTP_BAD_REQUEST,
            'detail' => 'The requested authentication provider is not supported.',
        ],
        MissingOAuthParametersException::class => [
            'error_code' => 'missing_oauth_parameters',
            'status' => Response::HTTP_BAD_REQUEST,
            'detail' => 'The authentication request is missing required parameters.',
        ],
        ProviderMismatchException::class => [
            'error_code' => 'provider_mismatch',
            'status' => Response::HTTP_BAD_REQUEST,
            'detail' => 'The authentication provider does not match the original request.',
        ],
        InvalidStateException::class => [
            'error_code' => 'invalid_state',
            'status' => Response::HTTP_UNPROCESSABLE_ENTITY,
            'detail' => 'The authentication request could not be verified.',
        ],
        StateExpiredException::class => [
            'error_code' => 'state_expired',
            'status' => Response::HTTP_UNPROCESSABLE_ENTITY,
            'detail' => 'The authentication request has expired. Please try again.',
        ],
        OAuthEmailUnavailableException::class => [
            'error_code' => 'provider_email_unavailable',
            'status' => Response::HTTP_UNPROCESSABLE_ENTITY,
            'detail' => 'The authentication provider did not return an email address.',
        ],
        UnverifiedProviderEmailException::class => [
            'error_code' => 'unverified_provider_email',
            'status' => Response::HTTP_UNPROCESSABLE_ENTITY,
            'detail' => 'The authentication provider did not return a verified email address.',
        ],
        DuplicateEmailException::class => [
            'error_code' => 'duplicate_email',
            'status' => Response::HTTP_CONFLICT,
            'detail' => 'Email address matches multiple local users; automatic linking is blocked.',
        ],
        UnconfirmedAccountLinkException::class => [
            'error_code' => 'unconfirmed_account_link',
            'status' => Response::HTTP_CONFLICT,
            'detail' => 'An unconfirmed account has this email. Confirm it and reset the password.',
        ],
        SocialIdentityUnlinkedException::class => [
            'error_code' => 'social_identity_unlinked',
            'status' => Response::HTTP_CONFLICT,
            'detail' => 'This provider account was unlinked. Sign in another way to link it again.',
        ],
        ProviderAlreadyLinkedException::class => [
            'error_code' => 'provider_already_linked',
            'status' => Response::HTTP_CONFLICT,
            'detail' => 'This provider is already linked to your account.',
        ],
        ProviderAccountAlreadyLinkedException::class => [
            'error_code' => 'provider_account_already_linked',
            'status' => Response::HTTP_CONFLICT,
            'detail' => 'This provider account is already linked to another user.',
        ],
        OAuthProviderException::class => [
            'error_code' => 'provider_unavailable',
            'status' => Response::HTTP_SERVICE_UNAVAILABLE,
            'detail' => 'The authentication provider is currently unavailable. Try again later.',
        ],
    ];

    private const LOG_MESSAGE_PREFIX = 'OAuth flow failed: ';

    public function __construct(
        private readonly LoggerInterface $logger,
    ) {
    }

    public function __invoke(ExceptionEvent $event): void
    {
        $exception = $event->getThrowable();
        $mapping = $this->mappingFor($exception);

        if ($mapping === null || $this->shouldIgnoreException($event, $exception)) {
            return;
        }

        $this->logger->error(
            self::LOG_MESSAGE_PREFIX . $exception->getMessage(),
            [
                'error_code' => $mapping['error_code'],
                'exception' => $exception,
            ]
        );

        $event->setResponse($this->buildProblemResponse($mapping));
    }

    /**
     * @return array{error_code: string, status: int, detail: string}|null
     */
    private function mappingFor(Throwable $exception): ?array
    {
        return self::ERROR_CODE_MAP[$exception::class] ?? null;
    }

    private function shouldIgnoreException(ExceptionEvent $event, Throwable $exception): bool
    {
        return $exception instanceof DuplicateEmailException
            && !$this->isOAuthSocialCallbackRequest($event);
    }

    /**
     * @param array{error_code: string, status: int, detail: string} $mapping
     */
    private function buildProblemResponse(array $mapping): JsonResponse
    {
        $status = $mapping['status'];

        return new JsonResponse(
            [
                'type' => "/errors/{$status}",
                'title' => 'An error occurred',
                'detail' => $mapping['detail'],
                'status' => $status,
                'error_code' => $mapping['error_code'],
            ],
            $status,
            ['Content-Type' => 'application/problem+json']
        );
    }

    private function isOAuthSocialCallbackRequest(ExceptionEvent $event): bool
    {
        return preg_match(
            self::OAUTH_SOCIAL_CALLBACK_PATTERN,
            $event->getRequest()->getPathInfo()
        ) === 1;
    }
}

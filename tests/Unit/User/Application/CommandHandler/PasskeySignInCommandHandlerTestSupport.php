<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Shared\Application\Normalizer\EmailNormalizer;
use App\User\Application\Command\CompletePasskeySignInCommand;
use App\User\Application\Command\StartPasskeySignInCommand;
use App\User\Application\CommandHandler\CompletePasskeySignInCommandHandler;
use App\User\Application\CommandHandler\StartPasskeySignInCommandHandler;
use App\User\Application\DTO\PasskeyAuthenticationResult;
use App\User\Application\DTO\PasskeyConfiguration;
use App\User\Application\DTO\PasskeyOptionsResult;
use App\User\Application\Factory\ExpiringPendingTwoFactorFactory;
use App\User\Application\Factory\IdFactoryInterface;
use App\User\Application\Factory\IssuedSessionFactoryInterface;
use App\User\Application\Factory\PasskeyAuthenticationResultFactory;
use App\User\Application\Factory\PasskeyOptionsFactory;
use App\User\Application\Factory\PasskeyPendingTwoFactorResultFactory;
use App\User\Application\Provider\AccountLockoutProviderInterface;
use App\User\Application\Query\FindUserByEmailQueryHandler;
use App\User\Application\Resolver\PasskeyChallengeResolver;
use App\User\Application\Resolver\PasskeyCredentialResolver;
use App\User\Application\Resolver\PasskeyUserResolver;
use App\User\Application\Service\PasskeyAuthenticationIssuer;
use App\User\Application\Transformer\PasskeyEncodingTransformer;
use App\User\Application\Validator\PasskeyAccountLockoutValidator;
use App\User\Application\Validator\PasskeyCredentialValidatorInterface;
use App\User\Application\Validator\PasskeySignInValidator;
use App\User\Domain\Factory\PendingTwoFactorFactory;
use App\User\Domain\Repository\PasskeyChallengeRepositoryInterface;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use App\User\Domain\Repository\PendingTwoFactorRepositoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use App\User\Infrastructure\Converter\PasskeyJsonConverter;
use App\User\Infrastructure\Factory\PasskeyCredentialDescriptorFactory;
use App\User\Infrastructure\Factory\PasskeyPublicKeyOptionsFactory;
use App\User\Infrastructure\Factory\PasskeyWebauthnFactory;
use App\User\Infrastructure\Publisher\SignInPublisherInterface;
use Psr\Log\NullLogger;

final class PasskeySignInCommandHandlerTestSupport
{
    private AccountLockoutProviderInterface $lockoutProvider;

    public function __construct(
        private readonly UserRepositoryInterface $userRepository,
        private readonly PasskeyCredentialRepositoryInterface $credentialRepository,
        private readonly PasskeyChallengeRepositoryInterface $challengeRepository,
        private readonly IdFactoryInterface $idFactory,
        private readonly PasskeyCredentialValidatorInterface $credentialValidator,
        private readonly IssuedSessionFactoryInterface $sessionFactory,
        private readonly PendingTwoFactorRepositoryInterface $pendingTwoFactorRepository,
        private readonly SignInPublisherInterface $signInPublisher,
        private readonly PasskeyCommandHandlerTestObjects $objects
    ) {
        $this->lockoutProvider = new PasskeyAccountLockoutProviderStub(false);
    }

    public function useLockoutProvider(AccountLockoutProviderInterface $lockoutProvider): void
    {
        $this->lockoutProvider = $lockoutProvider;
    }

    public function start(string $email, bool $rememberMe): PasskeyOptionsResult
    {
        $command = new StartPasskeySignInCommand($email, $rememberMe);
        $this->createStartHandler()->__invoke($command);

        return $command->getResponse();
    }

    /**
     * @param array<string, scalar|array|null> $credentialPayload
     */
    public function complete(array $credentialPayload): PasskeyAuthenticationResult
    {
        $command = new CompletePasskeySignInCommand(
            $this->objects->token('challengeId'),
            $credentialPayload,
            $this->objects->user('ipAddress'),
            $this->objects->user('userAgent')
        );
        $this->createCompleteHandler()->__invoke($command);

        return $command->getResponse();
    }

    private function createStartHandler(): StartPasskeySignInCommandHandler
    {
        return new StartPasskeySignInCommandHandler(
            new PasskeyUserResolver(
                $this->userRepository,
                new FindUserByEmailQueryHandler($this->userRepository, new EmailNormalizer())
            ),
            $this->createOptionsFactory()
        );
    }

    private function createCompleteHandler(): CompletePasskeySignInCommandHandler
    {
        return new CompletePasskeySignInCommandHandler(
            new PasskeyChallengeResolver($this->challengeRepository),
            $this->createSignInValidator(),
            new PasskeyPendingTwoFactorResultFactory(
                $this->pendingTwoFactorRepository,
                new ExpiringPendingTwoFactorFactory(
                    new PendingTwoFactorFactory(),
                    $this->idFactory
                )
            ),
            new PasskeyAuthenticationIssuer(
                new PasskeyAuthenticationResultFactory($this->sessionFactory),
                $this->signInPublisher,
                new NullLogger()
            )
        );
    }

    private function createSignInValidator(): PasskeySignInValidator
    {
        return new PasskeySignInValidator(
            new PasskeyCredentialResolver($this->credentialRepository, new NullLogger()),
            new PasskeyUserResolver(
                $this->userRepository,
                new FindUserByEmailQueryHandler($this->userRepository, new EmailNormalizer())
            ),
            $this->credentialValidator,
            $this->credentialRepository,
            new PasskeyAccountLockoutValidator(
                $this->lockoutProvider,
                $this->signInPublisher,
                new EmailNormalizer()
            )
        );
    }

    private function createOptionsFactory(): PasskeyOptionsFactory
    {
        $configuration = new PasskeyConfiguration(
            $this->objects->user('rpId'),
            $this->objects->user('rpName'),
            [$this->objects->user('origin')],
            300,
            300
        );

        return new PasskeyOptionsFactory(
            $configuration,
            new PasskeyEncodingTransformer(),
            new PasskeyPublicKeyOptionsFactory(
                $configuration,
                new PasskeyCredentialDescriptorFactory(new PasskeyEncodingTransformer()),
                new PasskeyJsonConverter(new PasskeyWebauthnFactory($configuration))
            ),
            $this->challengeRepository,
            $this->idFactory
        );
    }
}

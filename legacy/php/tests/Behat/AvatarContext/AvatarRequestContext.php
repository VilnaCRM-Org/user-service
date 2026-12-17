<?php

declare(strict_types=1);

namespace App\Tests\Behat\AvatarContext;

use App\Tests\Behat\UserContext\UserContext;
use App\Tests\Behat\UserContext\UserOperationsState;
use App\User\Domain\Repository\UserRepositoryInterface;
use Behat\Behat\Context\Context;
use Behat\Behat\Hook\Scope\BeforeScenarioScope;
use Symfony\Component\HttpFoundation\File\UploadedFile;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpKernel\KernelInterface;

final class AvatarRequestContext implements Context
{
    private const FIXTURES = __DIR__ . '/../../Fixtures/Avatar/';

    public function __construct(
        private readonly UserOperationsState $state,
        private readonly AvatarScenarioState $avatar,
        private readonly KernelInterface $kernel,
        private readonly UserRepositoryInterface $userRepository,
        private readonly AvatarStorageDirectory $storageDirectory,
    ) {
    }

    /**
     * @BeforeScenario
     */
    public function resetAvatarState(BeforeScenarioScope $scope): void
    {
        $this->avatar->reset();
    }

    /**
     * @Given I note the number of stored avatars
     */
    public function iNoteTheNumberOfStoredAvatars(): void
    {
        $this->avatar->noteStoredCount($this->storageDirectory->count());
    }

    /**
     * @Given I remember the avatar object of user :email
     */
    public function iRememberTheAvatarObjectOfUser(string $email): void
    {
        $this->avatar->remember((string) $this->userRepository
            ->findByEmail($email)
            ?->getAvatarKey());
    }

    /**
     * @When I upload the avatar fixture :fixture for the current user
     */
    public function iUploadTheAvatarFixtureForTheCurrentUser(string $fixture): void
    {
        $this->upload($this->currentUserId(), self::FIXTURES . $fixture, $fixture);
    }

    /**
     * @When I upload the avatar fixture :fixture for user :email
     */
    public function iUploadTheAvatarFixtureForUser(string $fixture, string $email): void
    {
        $this->upload(UserContext::getUserIdByEmail($email), self::FIXTURES . $fixture, $fixture);
    }

    /**
     * @When I upload an avatar file of :bytes bytes for the current user
     */
    public function iUploadAnAvatarFileOfBytesForTheCurrentUser(int $bytes): void
    {
        $path = (string) tempnam(sys_get_temp_dir(), 'avatar-big-');
        file_put_contents($path, str_repeat('A', $bytes));

        try {
            $this->upload($this->currentUserId(), $path, 'big.png');
        } finally {
            unlink($path);
        }
    }

    /**
     * @When I send an avatar upload without a file part for the current user
     */
    public function iSendAnAvatarUploadWithoutAFilePartForTheCurrentUser(): void
    {
        $this->send('POST', $this->avatarUri($this->currentUserId()), []);
    }

    /**
     * @When I remove the avatar of the current user
     */
    public function iRemoveTheAvatarOfTheCurrentUser(): void
    {
        $this->send('DELETE', $this->avatarUri($this->currentUserId()));
    }

    /**
     * @When I remove the avatar of user :email
     */
    public function iRemoveTheAvatarOfUser(string $email): void
    {
        $this->send('DELETE', $this->avatarUri(UserContext::getUserIdByEmail($email)));
    }

    /**
     * @When I delete the current user
     */
    public function iDeleteTheCurrentUser(): void
    {
        $this->send('DELETE', '/api/users/' . $this->currentUserId());
    }

    /**
     * @When I request the avatar path :path
     */
    public function iRequestTheAvatarPath(string $path): void
    {
        $this->sendAnonymously('GET', $path);
    }

    /**
     * @When I request the avatar URL from the last response
     */
    public function iRequestTheAvatarUrlFromTheLastResponse(): void
    {
        $this->sendAnonymously('GET', $this->avatar->avatarPath());
    }

    /**
     * @When I query the avatarUrl of the current user via GraphQL
     */
    public function iQueryTheAvatarUrlOfTheCurrentUserViaGraphQL(): void
    {
        $this->graphQl(sprintf(
            '{ user(id: "/api/users/%s") { id avatarUrl } }',
            $this->currentUserId()
        ));
    }

    /**
     * @When I execute GraphQL mutation removeAvatarUser for the current user
     */
    public function iExecuteRemoveAvatarUserForTheCurrentUser(): void
    {
        $this->removeAvatarViaGraphQl($this->currentUserId());
    }

    /**
     * @When I execute GraphQL mutation removeAvatarUser for user :email
     */
    public function iExecuteRemoveAvatarUserForUser(string $email): void
    {
        $this->removeAvatarViaGraphQl(UserContext::getUserIdByEmail($email));
    }

    private function removeAvatarViaGraphQl(string $userId): void
    {
        $this->graphQl(sprintf(
            'mutation { removeAvatarUser(input: {id: "/api/users/%s"}) { user { id avatarUrl } } }',
            $userId
        ));
    }

    private function upload(string $userId, string $path, string $name): void
    {
        $file = new UploadedFile($path, $name, null, UPLOAD_ERR_OK, true);

        $this->send('POST', $this->avatarUri($userId), ['avatar' => $file]);
    }

    /**
     * @param array<string, UploadedFile> $files
     */
    private function send(string $method, string $uri, array $files = []): void
    {
        $this->dispatch($method, $uri, $files, $this->headers());
    }

    private function sendAnonymously(string $method, string $uri): void
    {
        $headers = $this->headers();
        unset($headers['HTTP_AUTHORIZATION']);

        $this->dispatch($method, $uri, [], $headers);
    }

    /**
     * @param array<string, UploadedFile> $files
     * @param array<string, string> $headers
     */
    private function dispatch(string $method, string $uri, array $files, array $headers): void
    {
        if ($method === 'POST') {
            $headers['CONTENT_TYPE'] = 'multipart/form-data';
        }

        $request = Request::create($uri, $method, [], [], $files, $headers);
        $this->state->response = $this->kernel->handle($request);
    }

    private function graphQl(string $query): void
    {
        $request = Request::create(
            '/api/graphql',
            'POST',
            [],
            [],
            [],
            $this->headers() + ['CONTENT_TYPE' => 'application/json'],
            (string) json_encode(['query' => $query])
        );
        $response = $this->kernel->handle($request);
        $this->state->response = $response;
        $this->avatar->recordGraphQlBody((string) $response->getContent());
    }

    /**
     * @return array<string, string>
     */
    private function headers(): array
    {
        $headers = ['HTTP_ACCEPT' => 'application/json'];
        $token = $this->state->accessToken;
        if (is_string($token) && $token !== '') {
            $headers['HTTP_AUTHORIZATION'] = 'Bearer ' . $token;
        }

        $ip = $this->state->clientIpAddress;
        if (is_string($ip) && $ip !== '') {
            $headers['REMOTE_ADDR'] = $ip;
        }

        return $headers;
    }

    private function avatarUri(string $userId): string
    {
        return sprintf('/api/users/%s/avatar', $userId);
    }

    private function currentUserId(): string
    {
        $email = $this->state->currentUserEmail;
        if (!is_string($email) || $email === '') {
            throw new \RuntimeException('Current user is not set for this scenario.');
        }

        return UserContext::getUserIdByEmail($email);
    }
}
